# Agent Collaboration Policy

## Tool execution and Codemode

- For all future work in this repository, use Codemode (`codemode`) for tool execution and orchestration whenever the needed tools are available through it.
- Batch independent tool calls in one Codemode execution and keep dependent steps sequential.
- Tools not exposed through Codemode, such as collaboration tools, may be called directly as required by their API.

## Model roles

- Use `gpt-6.3-astra` for the root orchestrator and all subagents.
- Only subagents may write or modify code, including production code, tests, scripts, migrations, and configuration.
- The root orchestrator owns task decomposition, architectural decisions, assignment boundaries, orchestration, integration review, validation, and commits.
- Give each subagent a concrete, bounded task with explicit files or module ownership. Avoid overlapping write scopes between agents.
- If `gpt-6.3-astra` is unavailable, tell the user before substituting another model. Do not silently change the requested model.

## Working agreement

1. Inspect the relevant code and repository instructions before assigning work.
2. Keep the domain and application crates independent of GPUI, Tauri, HTTP clients, and persistence frameworks.
3. Delegate every implementation and code-writing task to subagents, whether or not parallel execution is useful. The root orchestrator may inspect code and request revisions.
4. The root orchestrator must review all resulting diffs for architecture, correctness, security, and unintended changes.
5. Run formatting, focused tests, workspace tests, and Clippy as appropriate before committing.
6. Keep native macOS (arm64/x86_64) and Linux x86_64 Wayland as the supported desktop runtime targets; the upstream Linux dependency's bundled X11 feature is accepted for builds, but X11 runtime support and Windows remain out of scope.
7. Keep Jira writes limited to explicit, user-confirmed comment creation, assignment changes, status transitions, and watching or unwatching the authenticated account through dedicated write ports. Dispatch each confirmed write once with no retry; prohibit automatic Jira writes, issue deletion, other issue edits, and attachment mutations. Local cache, preferences, notification state, and sync cursors may be written locally.
8. Keep commits granular and Mitchell-style: each commit should contain one coherent, independently reviewable and validated change where practical, use an imperative conventional-style subject, avoid unrelated cleanup or mixed milestones, and separate policy or documentation-only changes when sensible. Only the root orchestrator may create commits.
9. Every UI regression fix or new UI behavior must add deterministic local Native Shell headless coverage where feasible. Keep these tests local-only (never CI), fixture-based, free of Jira credentials, network access, and Jira writes, and use semantic accessibility assertions for behavior and identity plus bounded layout assertions for geometry and rendering. Use `cargo test-ui` for package tests, `cargo test-e2e` for focused cross-screen journeys, and `cargo test-all` for workspace coverage. Native runtime checks remain separate manual validation.

## Agent skills

### UI design and implementation

- Use the `ui-taste` skill for UI design, layout, implementation, and visual review. Read its relevant playbooks before making UI changes.
- Extend the repository's existing styles, components, and design tokens unless the task explicitly approves a redesign.
- Verify native UI changes with scoped, deterministic local fixture coverage and visual review where feasible. Keep fixture verification local-only and isolated from Jira credentials, network access, and Jira writes.
- The skill workflow and verification must not require an external design service or account; optional reference services are never prerequisites.

### Issue tracker

Issues and PRDs are tracked in GitHub Issues. See `docs/agents/issue-tracker.md`.

### Triage labels

Use the default canonical triage labels. See `docs/agents/triage-labels.md`.

### Domain docs

This is a single-context repository. See `docs/agents/domain.md`.
