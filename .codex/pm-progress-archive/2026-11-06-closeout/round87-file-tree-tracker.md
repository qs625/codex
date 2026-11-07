# Round87: file tree load tracker narrow NO-GO

dev1 base b42b38257d322d442fd9d5e7f62114b0a2b4cc20, tracked clean;
historical annotation-input-inspect/generated assets preserved. Fixed reviewer
independently confirms NO-GO. No product edits/tests/build/Cargo/fmt/cache.
History: exclusions round7 protects removedPaths invalidation/token/root fence;
old3dca031ce is14-line test-only non-null generation proof, not tracker audit.
This closure covers tracker state only, not path/cache algorithms.

fileTreeLiveRefresh.ts:3–75 holds four facts, all consumed by six APIs and
useFileTreeController: create44/begin58, generation success/error fences82/114,
invalidate95,finish126,request149,loading ensure160,reset188;
finish pending138 triggers followup139. No unused API or extra writer.
App989 hook→ensure2999/toggle4149/4322→RightPanel4017/FilePanel4363/
recursive node4456/click4485. FilePanel is in RightPanel, no separate file.
UI loadingPath is one display value; controller214–220/232–236 can load
multiple directories, so it cannot replace per-path busy state.

State matrix:
- idle begin increments N,stores g,sets loading and returns g.
- busy begin returns null unchanged.
- idle refresh returns true; busy refresh coalesces pending and returns false.
- matching finish releases loading,consumes pending and preserves generation.
- stale finish changes nothing and returns no ownership/no followup.
- invalidate increments N per path,writes tombstone,clears loading/pending.
- reset clears containers but preserves N; same-path new request cannot reuse g.

Generation retains completed/tombstone identity, not merely active loads.
Replacing sets with record-valued map still preserves all facts and adds no
responsibility retirement. Pending and counter have actual independent duties.
Hook owns I/O/cache/error and session/root/watch phases. Success/error after
await checks session,g,thread,cwd before projection; finally finishes tracker
then independently checks session/root and ownership before display/followup.
Root/thread reset increments session. Watch disposed/id/session/cwd guards and
late-watch cleanup remain separate. No mounted-load cancellation claim.

Real tracker tests at106/119/135 protect followup,invalidated-old-owner and
reset identity/pending. Four other module tests cover paths/cache outside audit.
Hook four tests11/31/50/65 and RightPanel3721/5289 are source regex assertions,
not mounted async/unmount proof. No tests executed. Busy rebegin/idle refresh/
coalescing/multi-directory/pending invalidation/late success-error/root/unmount
full dynamic matrix is not proven; coverage limits alone are not bug evidence.
No test expansion justified for zero diff.

Complete removable closure/API/dependency/diagnostic gain0. Reopen only on
new concrete responsibility/consumer evidence; no container rewrite for count.
No new stable project fact or preference; existing ownership rules suffice.
