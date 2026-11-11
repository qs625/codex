# Browser zero-tab installed-effective — 2026-11-02

- Contract: startup and close-last/destroyed-last remain truly empty; only
  explicit user/internal navigation intent creates a tab; local HTML preview
  atomically creates and targets one tab; stale IPC completion cannot restore
  a ghost.
- Implementation merge `85dfe31e2bce28c1459138005fbc0782f483a8a6`;
  revision-ordering merge `3968a3a0befcfbaeb301780fddb666aedcadb037`;
  final owner fix `65b83476649e929ecb65586eeff4e3d3db220c58`;
  canonical merge `6dca2904a2c25515b3a3b72eeb70c35446497081`.
- Installed failure: main/CDP and empty content were correct after close-last,
  but renderer retained a selected synthetic `New tab`; latest revision had
  arrived.
- Root cause: `projectBrowserPanelStateForSurface` classified modern state by
  `tabs.length > 0`; explicit `tabs: []` fell through to the legacy active-only
  fallback and synthesized `browser-tab-active`.
- Fix: any array-valued `tabs`, including `[]`, is authoritative; only a
  missing field uses the legacy fallback.
- Validation: fixed reviewer Final PASS; RightPanel 130/130; Electron
  Browser/remote-debug/security 112/112; production build PASS; typecheck adds
  no error beyond four existing baselines; formatting/diff checks PASS.
- Runtime Capsule release
  `sha256:53eeb4db747c872f26d5c56dc9df82de740465ed21bfe9ecfecf5326971d8bec`;
  source `6dca2904a2c25515b3a3b72eeb70c35446497081`; staging activation
  `capsule-1793595777736-8d1c96e691d649f3`; control activation
  `107477bb-c492-436f-be6b-4cc919b0da6c`; restart
  `call_40fbb7a5d06244c8b615d8d91cef9994`; Launcher `committed_active`.
- Installed evidence: startup has zero tabs; explicit New Tab creates one;
  close-last returns to `tabCount=0` and `closeCount=0`; console 0/0. Clicking
  canonical `review.html` from zero-tab creates exactly one opaque
  `morpheus-file-preview://document/.../review.html` tab; the page and embedded
  screenshots render; closing returns to zero tabs.
- Historical Launcher supervision remains `degraded`; no host/process-clean
  claim is made.
- Inter-agent directionality/Annotation remains
  `design_complete_awaiting_user_approval`; no implementation was assigned.
