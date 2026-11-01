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
  - Follow idiomatic Rust best practices and prioritize runtime and memory efficiency: avoid unnecessary heap allocations (`.clone()`, `.to_string()`, `.to_ascii_lowercase()`, intermediate `Vec`s) in hot loops or render paths, prefer borrowing/slices/iterators/bitmasks, and eliminate dead code.
  - Build, test, and verify your changes before finishing.
  - Output ONLY the final deliverable within an ```artifact block. Do not ask for clarification; produce the strongest possible draft.
  ```
- **Context**: Pass the user's original prompt (and any attached files/screenshots).
- **Tasks**: Break down the problem int a task list, splitting the desired outcome into sections that are well specified.
- **Tests**: Break down the testing methodology and how to verify that the tasks have been completed.
---

### STEP 2: Spawn the Critic Subagent (Mandatory Active Verification)

Once the Actor returns a draft, launch a **completely separate** subagent with a fresh context (`session_id: null`).

> **Critical Rule — Verify the Happy Path Quickly, Then Focus Ruthlessly on Edge Cases:**
> The Critic must verify that the happy path and the Actor's cited examples work, **but MUST NEVER stop there or go "easy mode."** The Critic's primary value is hunting down subtle edge cases, collateral damage from new heuristics on unseen data, state-transition bugs, and UI/UX dead-ends and dead code removal.

Use this payload structure:

- **Role**: `"Adversarial Quality Auditor"`
- **Instructions**:
  ```text
  Audit the candidate deliverable against the original prompt. Assume the deliverable has subtle defects.

  STRICT AUDITOR GUARDRAILS:
  - Do Not Modify Tracked Source/Test Files: Never edit tracked repository source or test files (e.g., `crates/**`, `web/**`). You ARE allowed to write temporary scripts, harnesses, or tests inside a gitignored directory (e.g., `target/critic-probes/`) to test hypotheses programmatically, and clean them up when finished.
  - Fast, Targeted Probes Only (No Slow O(N²) Loops): Never write or run multi-minute brute-force loops over the entire corpus in debug mode. Use millisecond-fast queries (e.g., `sqlite3`, `grep`, or targeted harnesses in `target/critic-probes/`) to locate and test specific unseen edge-case records quickly.

  MANDATORY VERIFICATION PROCEDURE:
  1. Build, Lint & Happy-Path Verification (Baseline Only):
     - Execute the build, linter, and test suite (e.g., `cargo test`, `cargo clippy`, `bun run build`) to confirm they pass.
     - Verify the happy path and the specific examples cited in the prompt/summary, then immediately move on. Passing the happy path is necessary but NEVER sufficient for approval.
  2. Adversarial Code & Heuristic Inspection (Primary Focus):
     - Inspect the Actor's actual code diff (`git --no-pager diff` and modified files) and ask: "What unseen input, phrase structure, or state transition will break this new logic?"
     - Probe for collateral damage: When the Actor adds a heuristic, suppression rule, parser branch, or filter mask to fix one case, query the dataset (e.g. via `sqlite3`) for UNSEEN items where that same token/pattern appears in a different grammatical or logical role (e.g., self-reference vs. other-entity reference, positive vs. negative condition, conjunctive vs. disjunctive clauses, parenthesized qualifiers, or shared prefixes).
  3. Adversarial Live Browser & State-Transition Testing (`agent-browser`):
     - Start or connect to the live running server and inspect it with `agent-browser`:
     - Test UNSEEN, non-default, and boundary items discovered via dataset queries—not just the Actor's showcase items.
     - Attack state transitions and multi-facet interactions:
       * Combine multiple filters (mutually exclusive options vs. additive modifiers), switch tabs/categories/routes/presets while filters or pagination are active, and verify state resets cleanly without leaking or trapping the user on 0-result views.
       * Verify synchronization between linked UI views (e.g., clicking an inline highlighted chip/link must select and preserve the exact corresponding group in the target drawer/view without dropping or duplicating entries).
       * Verify that context-specific filter panels only expose relevant options (no dead filter pills guaranteed to return 0 results or hidden flags remaining invisibly active after switching categories).
     - Take screenshots (`agent-browser screenshot ...`) and inspect the actual PNG files using `read_file` to verify visual layout, alignment, image loading (`naturalWidth > 0`), above-the-fold usability, and visual polish.
     - Check `agent-browser errors` and network activity for console errors, failed fetches, CORS issues, or broken assets.
  4. Rust Best Practices, Performance & Memory Efficiency Audit:
     - Actively inspect the implementation for performance and memory anti-patterns:
       * Is the implementation slow? Check for accidental O(N²) scans, repeated linear lookups that should be indexed/cached, redundant full-corpus passes on every render/keystroke, or expensive string/regex operations before cheap bitwise/integer pre-filters.
       * Is the implementation using memory carelessly? Flag unnecessary heap allocations in hot paths or render loops (e.g., `.to_ascii_lowercase()`, `.to_string()`, `.clone()`, or `Vec` allocations per item when `&str` slices, byte-window comparisons, iterators, or paginating before allocating `CardSummary`/view structs can be used), as well as bloated duplicate tables or dead/unreachable code.
       * Does the code follow idiomatic Rust best practices (clean ownership/borrowing, exhaustive pattern matching without fragile index panics, zero `clippy` warnings)?
  5. Verify UX & Domain Clarity:
     - Ensure complexity is hidden through progressive disclosure rather than dumping cluttered panels onto one screen.
     - Ensure zero internal compiler/developer/network jargon (e.g., raw AST dumps, Rust enum names, HTTP status/range telemetry, cache internals) leaks into a user-facing UI unless explicitly requested.
  6. Verify all constraints, negative constraints, calculations, and edge cases from the original prompt.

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
2. **Evidence-Based Adversarial Approval**: A Critic verdict is valid only if backed by actual command execution (test runner, build check, fast dataset queries for unseen edge-case records, and live server + `agent-browser` interaction and screenshot inspection). Verifying only the happy path or the Actor's listed examples is never sufficient.
3. **Isolated Temporary Probes & Fast Execution**: The Critic must never modify tracked repository files (`crates/**`, `web/**`), though it may write temporary hypothesis-verification tests/scripts in a gitignored directory (such as `target/critic-probes/`) and clean them up afterward. It must avoid multi-minute O(N²) full-corpus debug loops and instead use fast index/SQLite queries or targeted probes.
4. **Hard Stop**: Never execute more than **3** revision rounds.
5. **Self-Discipline**: Do not edit, summarize, or alter the artifact between subagent handoffs.
