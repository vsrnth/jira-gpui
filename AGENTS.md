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
2. Keep the domain and application crates independent of UI frameworks (including Tauri), HTTP clients, and persistence frameworks.
3. Delegate every implementation and code-writing task to subagents, whether or not parallel execution is useful. The root orchestrator may inspect code and request revisions.
4. The root orchestrator must review all resulting diffs for architecture, correctness, security, and unintended changes.
5. Run formatting, focused tests, workspace tests, and Clippy as appropriate before committing.
6. Keep native macOS 14+ on Apple silicon (arm64) and Linux x86_64 Wayland as the supported desktop runtime targets; the upstream Linux dependency's bundled X11 feature is accepted for builds, but X11 runtime support and Windows remain out of scope.
7. Keep Jira writes limited to explicit, user-confirmed comment creation, assignment changes, status transitions, and watching or unwatching the authenticated account through dedicated write ports. Dispatch each confirmed write once with no retry; prohibit automatic Jira writes, issue deletion, other issue edits, and attachment mutations. Local cache, preferences, notification state, and sync cursors may be written locally.
8. Keep commits granular and Mitchell-style: each commit should contain one coherent, independently reviewable and validated change where practical, use an imperative conventional-style subject, avoid unrelated cleanup or mixed milestones, and separate policy or documentation-only changes when sensible. Only the root orchestrator may create commits.
9. Run the native screenshot workflow below for every UI change. Every UI regression fix or new UI behavior must also add deterministic local Native Shell headless coverage where feasible. Keep both workflows local-only (never CI), fixture-based and free of Jira credentials, network access and Jira writes. Use semantic accessibility assertions for behavior and identity plus bounded layout assertions for geometry and rendering. Use `cargo test-ui` for package tests, `cargo test-e2e` for focused cross-screen journeys, and `cargo test-all` for workspace coverage. Keep manual checks for native interactions, platform integrations and packaging.

## Agent skills

### UI design and implementation

- Use the `ui-taste` skill for UI design, layout, implementation, and visual review. Read its relevant playbooks before making UI changes.
- Extend the repository's existing styles, components, and design tokens unless the task explicitly approves a redesign.
- The skill workflow and verification must not require an external design service or account; optional reference services are never prerequisites.

#### Desktop tuning loop for UI changes

1. Before editing the UI, follow the [native screenshot setup](docs/ui-automation.md#native-screenshots) and capture the affected scenarios from the repository root. Replace `issues` below with each affected scenario. Omit the scenario for shared UI changes that affect all screens. Add or extend a fixture scenario if the affected view or state is missing.

   ```bash
   cargo test-visual --before issues
   ```

2. Design primarily for windows at least 960 logical points wide. Tune at the default 1360×800, a 1440×900 laptop and a 1920×1080 monitor. Add 1366×768 for limited vertical space. For native captures, compare before and after in light and dark mode with the same fixture, selection, window size and pane widths.
3. Open **DESK-184**. Keep the sidebar, list and reader visible together. Check how many rows fit while keys, summaries and controls stay legible. Try keyboard and mouse navigation, then resize the list and window. Verify that Details reflows without clipping or losing the selection or draft. Check the navigation rail at 1,020 points of window width and the single-pane fallback below 760 points of workspace content. Test the main window down to its 720-point minimum. Keep narrow component and pane checks, including 320-point detail panes.
4. After editing, capture and compare the same scenarios. Inspect the actual PNGs and any highlighted differences for legibility, clipping, alignment and unintended changes. Keep the original reference throughout the change. Fix regressions and repeat both commands after further edits. Report intentional differences and link the local evidence. A pixel difference returns a nonzero exit code and needs review. Never refresh a reference just to clear a difference.

   ```bash
   cargo test-visual issues
   cargo test-visual-diff issues
   ```

5. Run the focused headless journey below alongside tests for the changed view, even without a desktop. If native capture or comparison is unavailable, report the specific blocker and unverified states, then continue with headless coverage. See the [README preview](README.md#preview-the-desktop-without-signing-in) for manual checks and the [UI testing guide](docs/ui-automation.md) for traces and benchmarks.

   ```bash
   cargo test-e2e desktop_reader_reflows_without_losing_the_selected_issue
   ```

### Issue tracker

Issues and PRDs are tracked in GitHub Issues. See `docs/agents/issue-tracker.md`.

### Triage labels

Use the default canonical triage labels. See `docs/agents/triage-labels.md`.

### Domain docs

This is a single-context repository. See `docs/agents/domain.md`.
