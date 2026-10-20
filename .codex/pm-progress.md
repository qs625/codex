# PM Progress

## Index

- [Current Goal](#current-goal)
- [Active Work](#active-work)
- [Installed Runtime Slice](#installed-runtime-slice)
- [Operational Notes](#operational-notes)
- [PM Progress Archive](pm-progress-archive/index.md)

## Current Goal

Improve the user-visible Root Worker composer/input responsiveness through one measurement-first frontend performance tranche. Current installed release is `sha256:515a50c8902312c3e31aaf12ca3fec339be4bc29c28f99e7d21a321d414ad8c5` from canonical `57315b9cddd4f0a958454024001c3916e98d1173`.

## Active Work

- id: frontend-renderer-performance-tranche
  owner: /self/owner_main
  reviewer: /self/owner_main/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: `main`
  task_type: exclusive_frontend_performance
  depends_on: canonical `c0c6e6a30`; installed release `515a50c8…`; existing long-conversation renderer/search/virtualization protections
  files: one measured Root Worker renderer hotspot and its focused tests/benchmark or profiling fixture
  base_commit: `c0c6e6a30`
  status: committed_pending_capsule_delivery
  design_intent: Improve a real user-visible frontend bottleneck with a measurement-first, one-change-at-a-time tranche. Establish repeatable input-to-paint or equivalent main-thread evidence, then apply the smallest optimization that removes proven repeated work or excessive rendering without weakening correctness.
  current_problem_model: The user reports obvious composer input lag in the current installed app. Browser DevTools and Device Toolbar opened during installed acceptance have been closed, and the lag persists. Authoritative page-level CDP baseline on the real long conversation used 20 fixed keystrokes: 20/20 produced a long task; input-to-first-rAF median was approximately 98–99 ms, range 94.6–113.7 ms and p95 approximately 112 ms. Conversation/RightPanel/Sidebar DOM mutations were zero while CPU samples concentrated in remark find/replace, micromark tokenize/write/consume and GFM autolink/table tokenization. The working model is that top-level draft updates rerender visible Conversation rows and repeat Markdown parsing even though reconciliation commits no Conversation DOM changes.
  invariants: visible item ordering/content and typed history semantics remain exact; live updates cannot be dropped or delayed beyond existing contracts; active commands, streaming, search, Compact boundaries, tab switching and reload remain correct; expanded audit detail stays exact; accessibility and user interaction remain unchanged.
  prohibited_paths: no optimization without baseline evidence; no deleting/truncating/hiding history; no memoization with stale dependency risk; no global polling slowdown; no broad rewrite, new state machine or unrelated UI redesign; no benchmark-only shortcut that bypasses production behavior.
  regression_matrix: measured baseline and identical after scenario; active streaming and command updates; long static conversation idle; search and Compact projection; tab switch/reload; collapsed and expanded tool/audit rows; focused frontend tests, production renderer build, changed-file formatting and diff check.
  next_action: PM builds one complete Runtime Capsule from canonical main, uses the repaired normal restart path, and reruns the exact installed long-conversation 20-keystroke scenario for authoritative after metrics.
  validation: Baseline shows 7 visible conversation rows, 176 Conversation DOM elements, 281 RightPanel elements and 133 Sidebar elements. The three highest CPU hotspots are one repeated render chain: remark transforms, micromark core tokenization/AST construction and GFM extension tokenization. Mutation count was approximately 18 per keystroke in composer/other regions only; Conversation, RightPanel and Sidebar each remained at zero. Second pass measured controlled-textarea input-to-microtask at 0–0.1 ms while eight CDP keydown round trips remained 94.9–113.5 ms and input-to-rAF remained 93.7–112.3 ms. Production symbols mapped App `a6`, ConversationPanel `kO`, ConversationVirtualList `h_`, MeasuredConversationCell `b_` and Sidebar `mO`; CPU still resolved to MessageRow Markdown/micromark/GFM. Projects and RightPanel have no evidence of material CPU contribution. Fixed reviewer completed two rounds, closed custom comparator prop omissions, render-phase ref mutation and bypassable guard findings, then final PASS with zero findings. Final implementation uses default `React.memo` all-props `Object.is` shallow comparison, empty-dependency stable callback proxies and commit-phase `useLayoutEffect` ref updates. Conversation focused tests 54/54, production renderer build (407 modules, 1.77 s; only existing >500 kB chunk warning), changed-file Prettier and `git diff --check` passed. PM inspected the exact three-file diff and accepted the design. Installed after benchmark remains pending because release `515a50c8…` predates the change.
  commit: `b0ceefc0f31535835ec228c7fb5d8cb1579f6dde`

## Installed Runtime Slice

- release: `sha256:515a50c8902312c3e31aaf12ca3fec339be4bc29c28f99e7d21a321d414ad8c5`
  source_commit: `57315b9cddd4f0a958454024001c3916e98d1173`
  status: installed_effective
  launcher: current/selected/active agree; previous `a105b413…`; pending selection and last failure empty
  processes: payload PID `82310`; app-server PID `82333`; both from the installed artifact
  validation: entrypoint executable; deep strict codesign passed; Browser DevTools non-crashed and docked right; native Device Toolbar and Responsive controls visible
  included_changes: restart arm-before-shutdown repair; Browser managed docked Device Mode repair; Computer Use P4a1 cooperative provenance guard

## Operational Notes

- The complete pre-cleanup progress snapshot is archived at [2026-10-20.md](pm-progress-archive/2026-10-20.md).
- Runtime delivery and Browser installed acceptance are complete.
- The active performance tranche is globally exclusive; no ordinary dev owner runs in parallel.
- Browser DevTools used for acceptance is closed. CDP target inspection after cleanup showed only the main renderer and an empty Browser page.
- A scheduled safe disk cleanup on 2026-10-20 released approximately 131 GiB while preserving source, history, current/previous/Seed and referenced candidates.
