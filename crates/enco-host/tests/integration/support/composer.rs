use super::*;

/// The factory composer's reserved name, as the host supplies it.
pub const COMPOSER: &str = "composer";
pub const COMPOSER_BYTES: &[u8] = b"scripted-composer";
pub const COMPOSER_ID: &str = "01M5TKQCBXJHD1X8JQPFDVJDDJ";

pub struct TestComposer;

/// What the scripted composers say of a fact that sends nothing of its own.
pub const NOTED: &str = "something happened here";

pub fn inline(role: Role, text: impl Into<String>) -> Inline {
    Inline {
        role,
        text: text.into(),
        sources: vec![],
    }
}

/// The note on `item`, when it sends nothing of its own: of a node, all that it said of itself.
fn note(item: &TranscriptItem, images: bool) -> Option<Inline> {
    let sent = |part: &Part| images || !matches!(part, Part::Image(_));
    if item.message.parts.iter().any(sent) {
        return None;
    }
    let text = match &item.fact {
        TranscriptFact::NodeIntroduced(introduction) => format!("{introduction:?}"),
        _ => NOTED.into(),
    };
    Some(inline(Role::User, text))
}

pub fn reply_plan(input: &ComposeInput) -> CompositionPlan {
    let images = input.reply.accepts.contains(&Modality::Image);
    let summary = input.transcript.summary.iter();
    let summary = summary.map(|summary| PlanItem::Message(inline(Role::System, summary)));
    let log = input.transcript.items.iter().map(|item| PlanItem::Log {
        pos: item.pos,
        images,
        note: note(item, images),
    });
    let items = summary.chain(log).collect();
    CompositionPlan {
        items,
        tools: input.tools.iter().map(|tool| tool.name.clone()).collect(),
        max_output_tokens: input.reply.budget.max_output_tokens.get(),
        omitted: vec![],
    }
}

/// A compaction of the history up to `upto` for `target`, whose request reads `text`.
pub fn compaction(upto: LogPos, target: &CompactionTarget, text: &str) -> Composition {
    Composition::Compact {
        upto,
        plan: CompositionPlan {
            items: vec![PlanItem::Message(inline(Role::User, text))],
            tools: vec![],
            max_output_tokens: target.budget.max_output_tokens.get(),
            omitted: vec![],
        },
    }
}

#[async_trait]
impl Composer for TestComposer {
    async fn compose(
        &self,
        _: &ComposerOptions,
        input: &ComposeInput,
    ) -> Result<Composition, Failure> {
        Ok(Composition::Plan(reply_plan(input)))
    }
}

/// Summarizes all but the latest Round once two tool results are unsummarized, since a summary
/// must leave history to answer; without a compaction, two results exhaust the scripted window.
pub struct HistoryComposer;

#[async_trait]
impl Composer for HistoryComposer {
    async fn compose(
        &self,
        _: &ComposerOptions,
        input: &ComposeInput,
    ) -> Result<Composition, Failure> {
        let transcript = &input.transcript;
        let results = transcript
            .items
            .iter()
            .flat_map(|item| &item.message.parts)
            .filter(|part| matches!(part, Part::ToolResult(_)))
            .count();
        if results < 2 {
            return Ok(Composition::Plan(reply_plan(input)));
        }
        let upto = transcript.items.last().and_then(|last| {
            transcript
                .round_ends
                .iter()
                .rev()
                .find(|end| **end < last.pos)
        });
        if let (Some(target), Some(upto)) = (&input.compaction, upto) {
            return Ok(compaction(*upto, target, "Summarize the scripted history"));
        }
        Err(Failure {
            code: code::CONTEXT_OVERFLOW.into(),
            message: "scripted window exhausted".into(),
            retryable: false,
        })
    }
}

pub fn composer_loaded(adapter: Arc<dyn Composer>) -> Loaded {
    Loaded {
        lifecycle: Arc::new(ScriptedLifecycle(Ok(()))),
        summary: "scripted composer".into(),
        config_schema: serde_json::json!({}),
        credentials: vec![],
        channel_origins: Vec::new(),
        secrets: Default::default(),
        composer: Some(LoadedComposer {
            schema: InputSchema::empty(),
            adapter,
        }),
        completion: None,
        embedding: None,
        decision: None,
        channel: None,
        tools: None,
    }
}

/// The fixture as code that also composes, taking the one option `option`; its provider
/// answers with `replies`.
pub fn composing(option: &str, replies: Vec<Result<Completion, Failure>>) -> Loaded {
    let provider = ScriptedProvider::new(replies);
    let mut loaded = fixture(provider.clone(), provider);
    let mut composer = composer_loaded(Arc::new(TestComposer)).composer;
    if let Some(composer) = &mut composer {
        composer.schema = InputSchema::parse(&serde_json::json!({
            "type": "object", "additionalProperties": false,
            "properties": {option: {"type": "string"}}, "required": []
        }))
        .unwrap();
    }
    loaded.composer = composer;
    loaded
}
