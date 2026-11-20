# Space recovery and historical b25 binding

All process bindings/holds here are historical, not current authorization.
All bytes below are observed filesystem available space, not per-inode reclaim.
Evidence roots are under `/Users/bytedance/.morpheus/analysis-artifacts/`.

## Completed cleanup scopes

All scopes retained roots, matched every removed direct-child identity, returned
exit0 with stderr0, and used fresh compiler/lsof/mount guards. The reviewed
algorithm SHA is c52273e0837b4b83730afd14ce64527f5abf41f86d4c547ed23be24c0b16c2a7.

- `debug-incremental-space-4890-20261119`: command77548,23 children,
  5012992000→9694863360B, receipt035862ba….
- `debug-incremental-space-740-20261119`: command63834,65 children,
  564375552→5015994368B, stdout9ce3bd11….
- `dev2-local-incremental-space-20261119`: command46760,183 children,
  5082820608→9925300224B; reviewed wrapper36aa21b7…,
  root dev16777233/ino268895078, stdout9e98ecda….
- `writer-validation-incremental-space-20261119`: command27597,45 children,
  2091143168→4713095168B, stdoutf758bb7e….
- `h2-before-space-download-cache-20261119`: command59681,1019 children across
  three roots (2 incremental dirs, Electron download zip,1016 `.crate` archives),
  2580750336→3239010304B, stdoutb938e85e….
  Extracted registry/src, linked binaries, symbols and evidence were preserved.

Nested fork build audit fixed PASS, REPORT44bfa226… in
`dev2-nested-build-readonly-20261119/`: build unit outputs are not temp.
A bounded test-executable sample had15941 OSO references; sealed b25 UUID differed.
No safe meaningful symbol/object deletion family was established; outputs retained.
Active browser caches were retained. `.sia` was absent. No safe50GB scope found.

H2 SPACE_STOP at2590617600B was honored before build. Existing release outputs
and sealed executable total≈663MB are only a persistent-output lower bound;
compile peak UNKNOWN. PM subsequently accepted finite ENOSPC risk and changed
only build-start guard3GiB→3000000000B. Performance/profile/env gates unchanged.

## Superseded installed b25

Source10a24a73/releaseb25 had discarded-clone guard and fe6 prewarm cancellation fix.
Capsule31567 exit0/288 entries verified; sole aborted restart actually activated.
Control549176/SHA054734ff…, Launcher34086→payload80117
(06:12:02/startIdentity1795039922052391)→server80127(06:12:05).
Binary SHA4863cb89958224221938400f4aa4622614380581e65d43287cd9c8ae4ee6c4fa,
UUID8B6EC95D-793E-324B-8C58-EEE6338DAEDA; rollback6ecc/sourcefe6.
Core112/28 receiptf2c3e5… and limited archive15/3 receipt87832f… fixed PASS;
fullDWARF UNKNOWN_NOT_RUN. This is superseded by installed dd08/source1ed.
