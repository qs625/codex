use super::*;
use protocol::items::{ConversationArtifactItem, ImageGenerationItem, PlanItem};
use protocol::memory_citation::MemoryCitationEntry;
use serde_json::json;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

#[derive(Clone, Copy, Default)]
struct Counts { calls: u64, requested: u64, frees: u64 }
thread_local! {
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    static COUNTS: Cell<Counts> = const { Cell::new(Counts { calls: 0, requested: 0, frees: 0 }) };
}
struct Allocator;
#[global_allocator]
static ALLOCATOR: Allocator = Allocator;
fn record(size: Option<usize>) {
    let _ = ACTIVE.try_with(|a| {
        if a.get() {
            let _ = COUNTS.try_with(|c| {
                let mut value = c.get();
                if let Some(size) = size { value.calls += 1; value.requested += size as u64; }
                else { value.frees += 1; }
                c.set(value);
            });
        }
    });
}
unsafe impl GlobalAlloc for Allocator {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 { record(Some(l.size())); unsafe { System.alloc(l) } }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 { record(Some(l.size())); unsafe { System.alloc_zeroed(l) } }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 { record(Some(n)); unsafe { System.realloc(p, l, n) } }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) { record(None); unsafe { System.dealloc(p, l) } }
}
struct Window;
impl Window {
    fn begin() -> Self {
        ACTIVE.with(|a| assert!(!a.get()));
        COUNTS.with(|c| c.set(Counts::default()));
        ACTIVE.with(|a| a.set(true));
        Self
    }
    fn finish(self) -> Counts { drop(self); COUNTS.with(Cell::get) }
}
impl Drop for Window {
    fn drop(&mut self) { let _ = ACTIVE.try_with(|a| a.set(false)); }
}

const CITED: &str = "hello<oai-mem-citation><citation_entries>\nMEMORY.md:1-2|note=[x]\n</citation_entries>\n<rollout_ids>\n019cc2ea-1dff-7902-8d40-c8f6e5d83cc4\n</rollout_ids></oai-mem-citation> world";
const PLAN: &str = "before\n<proposed_plan>\n- step\n</proposed_plan>\nafter";
const BAD: &str = "a<oai-mem-citation>junk</oai-mem-citation>b";
const EOF: &str = "x<oai-mem-citation>junk";
const ARTIFACT: &str = "before <<<MORPHEUS_ARTIFACT {\"title\":\"Demo\",\"mime_type\":\"text/html\"}>>><p>x</p>";

fn citation() -> MemoryCitation {
    MemoryCitation {
        entries: vec![MemoryCitationEntry { path:"MEMORY.md".into(), line_start:1, line_end:2, note:"x".into() }],
        rollout_ids: vec!["019cc2ea-1dff-7902-8d40-c8f6e5d83cc4".into()],
    }
}
struct Case {
    id: &'static str,
    input: AgentMessageItem,
    expected_message: AgentMessageItem,
    raw_facts: FinalizedTurnItemFacts,
    final_facts: FinalizedTurnItemFacts,
    plan: bool,
}
// All raw/visible/facts values below are fixture literals, not parser-derived.
fn case(id: &'static str, parts: &[&str], raw: Option<&str>, visible: &str, final_last: Option<&str>,
    phase: Option<MessagePhase>, plan: bool, existing: Option<MemoryCitation>,
    final_citation: Option<MemoryCitation>, raw_defer: bool, final_defer: bool) -> Case
{
    Case {
        id,
        input: AgentMessageItem {
            id:id.into(), content:parts.iter().map(|s| AgentMessageContent::Text { text:(*s).into() }).collect(),
            phase:phase.clone(), memory_citation:existing.clone(),
        },
        expected_message: AgentMessageItem {
            id:id.into(), content:vec![AgentMessageContent::Text { text:visible.into() }],
            phase, memory_citation:final_citation.clone(),
        },
        raw_facts: FinalizedTurnItemFacts {
            memory_citation:existing, last_agent_message:raw.map(str::to_owned),
            defers_mailbox_delivery_to_next_turn:raw_defer,
        },
        final_facts: FinalizedTurnItemFacts {
            memory_citation:final_citation,
            last_agent_message: final_last.map(str::to_owned),
            defers_mailbox_delivery_to_next_turn:final_defer,
        },
        plan,
    }
}
fn cases() -> Vec<Case> {
    let long = "界🙂".repeat(512);
    vec![
        case("s_empty", &[""], None, "", None, None, false, None, None, false, false),
        case("s_plain_short", &["hello"], Some("hello"), "hello", Some("hello"), None, false, None, None, true, true),
        case("s_unicode_long", &[&long], Some(&long), &long, Some(&long), Some(MessagePhase::FinalAnswer), false, None, None, true, true),
        case("s_whitespace", &[" \n\t"], None, " \n\t", None, None, false, None, None, false, false),
        case("s_valid_citation", &[CITED], Some(CITED), "hello world", Some("hello world"), None, false, None, Some(citation()), true, true),
        case("s_existing_citation_priority", &[CITED], Some(CITED), "hello world", Some("hello world"), None, false,
            Some(MemoryCitation::default()), Some(MemoryCitation::default()), true, true),
        case("s_malformed_citation", &[BAD], Some(BAD), "ab", Some("ab"), Some(MessagePhase::Commentary), false, None, None, false, false),
        case("s_eof_citation", &[EOF], Some(EOF), "x", Some("x"), None, false, None, None, true, true),
        case("s_plan_off", &[PLAN], Some(PLAN), PLAN, Some(PLAN), None, false, None, None, true, true),
        case("s_plan_on", &[PLAN], Some(PLAN), "before\nafter", Some("before\nafter"), None, true, None, None, true, true),
        case("s_artifact_literal", &[ARTIFACT], Some(ARTIFACT), ARTIFACT, Some(ARTIFACT), None, false, None, None, true, true),
        case("m_plain", &["a", "界", " b"], Some("a界 b"), "a界 b", Some("a界 b"), Some(MessagePhase::Commentary), false, None, None, false, false),
        case("m_citation_split", &["hello<oai-mem-", "citation><citation_entries>\nMEMORY.md:1-2|note=[x]\n</citation_entries>\n<rollout_ids>\n019cc2ea-1dff-7902-8d40-c8f6e5d83cc4\n</rollout_ids></oai-mem-citation> world"],
            Some(CITED), "hello world", Some("hello world"), None, false, None, Some(citation()), true, true),
        case("m_plan_split_on", &["before\n<proposed_", "plan>\n- step\n</proposed_plan>\nafter"],
            Some(PLAN), "before\nafter", Some("before\nafter"), None, true, None, None, true, true),
        case("m_plan_split_off", &["before\n<proposed_", "plan>\n- step\n</proposed_plan>\nafter"],
            Some(PLAN), PLAN, Some(PLAN), None, false, None, None, true, true),
        case("v_empty", &[], None, "", None, None, true, None, None, false, false),
    ]
}

fn assert_message(actual: &AgentMessageItem, expected: &AgentMessageItem) {
    assert_eq!(actual.id, expected.id);
    assert_eq!(actual.phase, expected.phase);
    assert_eq!(actual.memory_citation, expected.memory_citation);
    assert_eq!(actual.content.len(), expected.content.len());
    for (actual, expected) in actual.content.iter().zip(&expected.content) {
        let (AgentMessageContent::Text { text:a }, AgentMessageContent::Text { text:b }) = (actual, expected);
        assert_eq!(a, b);
    }
}
fn assert_facts(actual: &FinalizedTurnItemFacts, expected: &FinalizedTurnItemFacts) {
    assert_eq!(actual.memory_citation, expected.memory_citation);
    assert_eq!(actual.last_agent_message, expected.last_agent_message);
    assert_eq!(actual.defers_mailbox_delivery_to_next_turn, expected.defers_mailbox_delivery_to_next_turn);
}
fn capacities(message: &AgentMessageItem) -> (usize, Vec<(usize, usize)>) {
    (message.content.capacity(), message.content.iter().map(|entry| {
        let AgentMessageContent::Text { text } = entry;
        (text.len(), text.capacity())
    }).collect())
}
fn sample(c: &Case, mode: &str) -> serde_json::Value {
    let mut input = c.input.clone();
    input.content.reserve(3);
    for entry in &mut input.content {
        let AgentMessageContent::Text { text } = entry;
        text.reserve(31);
    }
    let retained = capacities(&input);
    let mut item = TurnItem::AgentMessage(input);
    let window = Window::begin();
    let facts = match mode {
        "finalize" => {
            let TurnItem::AgentMessage(message) = &mut item else { unreachable!() };
            finalize_agent_message_content(message, c.plan);
            None
        }
        "facts" => Some(finalized_turn_item_facts(&item)),
        "pair" => {
            let TurnItem::AgentMessage(message) = &mut item else { unreachable!() };
            finalize_agent_message_content(message, c.plan);
            Some(finalized_turn_item_facts(&item))
        }
        _ => unreachable!(),
    };
    let counts = window.finish();
    let TurnItem::AgentMessage(message) = &item else { unreachable!() };
    if mode == "facts" {
        assert_message(message, &c.input);
        assert_eq!(capacities(message), retained);
        assert_facts(facts.as_ref().unwrap(), &c.raw_facts);
    } else {
        assert_message(message, &c.expected_message);
        if let Some(facts) = &facts { assert_facts(facts, &c.final_facts); }
    }
    // Serialized comparison is additional evidence; typed assertions above retain
    // the None/Some(empty) distinctions hidden by skip_serializing_if.
    let expected = if mode == "facts" { &c.input } else { &c.expected_message };
    assert_eq!(serde_json::to_value(message).unwrap(), serde_json::to_value(expected).unwrap());
    json!({"calls":counts.calls, "requested":counts.requested, "frees":counts.frees})
}
fn other_items() {
    let items = [
        (TurnItem::ConversationArtifact(ConversationArtifactItem {
            id:"artifact".into(), title:"title".into(), source:None, mime_type:"text/html".into(),
            content:"<p>x</p>".into(), language:None, truncated:false,
        }), true),
        (TurnItem::ImageGeneration(ImageGenerationItem {
            id:"image".into(), status:"completed".into(), revised_prompt:None, result:"x".into(), saved_path:None,
        }), true),
        (TurnItem::Plan(PlanItem { id:"plan".into(), text:"plan".into() }), false),
    ];
    for (item, expected_defer) in items {
        let before = serde_json::to_value(&item).unwrap();
        assert_facts(&finalized_turn_item_facts(&item), &FinalizedTurnItemFacts {
            defers_mailbox_delivery_to_next_turn:expected_defer, ..Default::default()
        });
        assert_eq!(serde_json::to_value(&item).unwrap(), before);
    }
}

#[test]
fn actual_finalize_facts_pair() {
    other_items();
    let hidden = "<oai-mem-citation>junk</oai-mem-citation>";
    let stripped_to_empty = case("correctness_hidden_only", &[hidden], Some(hidden), "", None,
        None, false, None, None, true, false);
    for mode in ["finalize", "facts", "pair"] { sample(&stripped_to_empty, mode); }
    let cases = cases();
    // Warm real public paths and TLS; warm results are not report samples.
    for mode in ["finalize", "facts", "pair"] { sample(&cases[1], mode); }
    let mut reports = Vec::new();
    for c in &cases {
        for mode in ["finalize", "facts", "pair"] {
            let mut values = Vec::new();
            for _ in 0..32 { values.push(sample(c, mode)); }
            reports.push(json!({"case":c.id, "mode":mode,
                "input":serde_json::to_value(&c.input).unwrap(),
                "expected_final_message":serde_json::to_value(&c.expected_message).unwrap(),
                "expected_raw_facts":{"citation":c.raw_facts.memory_citation,
                    "last":c.raw_facts.last_agent_message, "defer":c.raw_facts.defers_mailbox_delivery_to_next_turn},
                "expected_final_facts":{"citation":c.final_facts.memory_citation,
                    "last":c.final_facts.last_agent_message, "defer":c.final_facts.defers_mailbox_delivery_to_next_turn},
                "samples":values}));
        }
    }
    std::fs::write(std::env::var("ROUND211_REPORT").unwrap(),
        serde_json::to_vec_pretty(&json!({"oracle":"PASS", "samples_per_case":32, "reports":reports})).unwrap()).unwrap();
}
