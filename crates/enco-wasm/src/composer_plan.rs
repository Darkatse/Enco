//! Accepts the plan a composer returns at the guest boundary.
//!
//! Records are destructured in full, so a field added on the guest's side fails to compile until
//! someone decides how it crosses. An identity the guest wrote that does not parse is a contract
//! failure of the plugin.
use crate::{bindings::composers as wire, convert};
use enco_core::*;
use enco_kernel::{Composition, CompositionPlan};

pub(super) fn composition(value: wire::Composition) -> Result<Composition, Failure> {
    Ok(match value {
        wire::Composition::Reply(value) => Composition::Plan(plan(value)?),
        wire::Composition::Compact(wire::Compaction { upto, plan: value }) => {
            Composition::Compact {
                upto: log_pos(upto),
                plan: plan(value)?,
            }
        }
    })
}

fn log_pos(value: wire::LogPos) -> LogPos {
    let wire::LogPos { epoch, seq } = value;
    LogPos {
        epoch: Epoch(epoch),
        seq: Seq(seq),
    }
}

fn plan(value: wire::Plan) -> Result<CompositionPlan, Failure> {
    let wire::Plan {
        items,
        tools,
        max_output_tokens,
        omitted,
    } = value;
    Ok(CompositionPlan {
        items: items.into_iter().map(plan_item).collect::<Result<_, _>>()?,
        tools,
        max_output_tokens,
        omitted: omitted
            .into_iter()
            .map(|wire::Omission { source, reason }| Omission { source, reason })
            .collect(),
    })
}

fn plan_item(item: wire::PlanItem) -> Result<PlanItem, Failure> {
    Ok(match item {
        wire::PlanItem::Message(value) => PlanItem::Message(inline(value)?),
        wire::PlanItem::Log(wire::LogRef { pos, images, note }) => PlanItem::Log {
            pos: log_pos(pos),
            images,
            note: note.map(inline).transpose()?,
        },
    })
}

fn inline(value: wire::Inline) -> Result<Inline, Failure> {
    let wire::Inline {
        role,
        text,
        sources,
    } = value;
    Ok(Inline {
        role: role.into(),
        text,
        sources: sources.into_iter().map(source).collect::<Result<_, _>>()?,
    })
}

fn source(wire::Source { id, hash }: wire::Source) -> Result<Source, Failure> {
    let hash = hash
        .parse()
        .map_err(|error| convert::bad(format!("composer source hash: {error}")))?;
    Ok(Source { id, hash })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(hash: String) -> wire::Composition {
        wire::Composition::Reply(wire::Plan {
            items: vec![wire::PlanItem::Message(wire::Inline {
                role: crate::bindings::enco::plugin::types::Role::System,
                text: "instructions".into(),
                sources: vec![wire::Source {
                    id: "instructions:AGENTS.md".into(),
                    hash,
                }],
            })],
            tools: vec!["fs_read".into()],
            max_output_tokens: 1024,
            omitted: vec![],
        })
    }

    #[test]
    fn a_malformed_source_hash_is_a_contract_failure() {
        let composed = composition(reply("invalid".into()));
        assert!(
            matches!(composed, Err(failure) if failure.code == code::PLUGIN_CONTRACT && failure.message.contains("source hash"))
        );
    }
}
