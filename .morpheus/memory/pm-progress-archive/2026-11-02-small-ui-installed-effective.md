# Small UI fixes installed-effective — 2026-11-02

- Projects root delete action:
  - owner `cc6dc2ad54f9ffb81f120f3cac1f44e7228279b3`
  - canonical merge `9c84d3dab7e09bdac412a0db0bdeab87a932d7b5`
  - idle width/min-width/flex-basis/margin/padding are zero; hover,
    focus-within and focus-visible restore 24px and the original margin.
- Workspace tab strip:
  - owner `82ab00221371b76da6b2afb6da231ef4c22dd699`
  - included in canonical source `089462809b793026fa255d42fb5c65dfcf22c5c4`
  - removed stale 158px/94px reservations for the deleted annotate trigger;
    tab list is `flex: 1 1 auto; min-width: 0` and retains horizontal scroll.
- Runtime Capsule:
  - release `sha256:7cb630dcd9d21726e5b2bf643d066eb60ad5781e79a2f093f5d37c9150e404c9`
  - activation `3cf9ed11-4b6f-461b-bde7-8126713148b3`
  - restart `call_2ec6e14a884c4e2ab934424baf0d7d1d`
  - Launcher `committed_active`
- Installed measurement:
  - list→Add gap 6px; Add→strip-right 8px instead of ~132px.
  - delete idle width 0; hover/focus width 24px and keyboard focus succeeds.
  - console 0 errors / 0 warnings.
- Historical Launcher supervision remains `degraded`; no host-clean claim.
