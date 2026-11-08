# Round210 realtime XML borrowing

Dev3 base3d45110bd; actual helper review PASS, validation/commit pending.
Only Cow import and private escape_xml_text change. No &<> bytes returns
borrowed original text; escapable text retains original &→<→> replace chain.
Public XML remains owned, wrapper/caller/escape output unchanged.
Extra marker scan is accepted CPU cost, not a measured speed improvement.
Temporary allocation/Drop/OOM timing retirement is accepted, not arbitrary
allocator/address/custom Drop equivalence.

History/exclusions screened: R209 intentionally preserved escape; adjacent
R34/R139/R143/R170/R181/webrtc closures do not cover this optimization.
Actual same public wrapper new baseline and after each25×32=800 rows;
warmups25 separate. Original11 permanent tests retained, no Cow variant mirror.

PM independently parsed all800 unique paired outputs, literal oracle,
retained values/capacity and stable per-case allocation deltas. No-escape
nonempty field saves3 allocations/3×byte length; both plain fields save6.
Mixed escaped input/plain delta saves3/33bytes; reverse3/15.
Long Unicode fallback saves6/73764. Both-escaped XML, six early/late markers,
entity, long late marker and two public None controls all unchanged.
Zeroed/realloc counts unchanged. Whole wrapper output and its final allocation
remain. Synthetic requested allocations, not RSS/online frequency/latency.

PM checked pre-run argv/cwd/toolchain/build env equality;181 input hashes
change only conversation.rs, tests/harness/runner/lock/manifests/config remain.
Baseline/after child0/runner0/guard/errornull. Full raw evidence:
`/tmp/round210-realtime-escape`.
Harness551fa954e960773c95be9bfd4e3a20f38c0bd68ade6ab3eea2feb5d7a138308d,
runner3435a9dde6aa870a88f6701232cccae2f848312f844aa03ce07b2b87f016d428.
