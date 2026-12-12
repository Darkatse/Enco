//! Accepts the plan a composer returns at the guest boundary.
//!
//! Records are destructured in full, so a field added on the guest's side fails to compile until
//! someone decides how it crosses. An identity the guest wrote that does not parse is a contract
//! failure of the plugin.
use crate::{bindings::composers as wire, convert};
use enco_core::*;
use enco_kernel::{Composition, CompositionItem, CompositionPlan};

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
        tools: tools
            .into_iter()
            .map(|wire::CapabilityId { node, name }| {
                Ok(CapabilityId {
                    node: node.parse().map_err(|error| {
                        convert::bad(format!("composer capability node: {error}"))
                    })?,
                    name,
                })
            })
            .collect::<Result<_, Failure>>()?,
        max_output_tokens,
        omitted: omitted
            .into_iter()
            .map(|wire::Omission { source, reason }| Omission { source, reason })
            .collect(),
    })
}

fn plan_item(item: wire::PlanItem) -> Result<CompositionItem, Failure> {
    Ok(match item {
        wire::PlanItem::Message(wire::Inline {
            role,
            text,
            sources,
        }) => CompositionItem::Message {
            role: role.into(),
            text,
            sources: sources
                .into_iter()
                .map(|wire::Source { id, hash }| {
                    Ok(Source {
                        id,
                        hash: hash.parse().map_err(|error| {
                            convert::bad(format!("composer source hash: {error}"))
                        })?,
                    })
                })
                .collect::<Result<_, Failure>>()?,
        },
        wire::PlanItem::Log(wire::LogRef { pos, images }) => CompositionItem::Log {
            pos: log_pos(pos),
            images,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(hash: String, node: String) -> wire::Composition {
        wire::Composition::Reply(wire::Plan {
            items: vec![wire::PlanItem::Message(wire::Inline {
                role: crate::bindings::enco::plugin::types::Role::System,
                text: "instructions".into(),
                sources: vec![wire::Source {
                    id: "instructions:AGENTS.md".into(),
                    hash,
                }],
            })],
            tools: vec![wire::CapabilityId {
                node,
                name: "fs_read".into(),
            }],
            max_output_tokens: 1024,
            omitted: vec![],
        })
    }

    #[test]
    fn malformed_guest_identities_are_contract_failures() {
        let bad_hash = composition(reply("invalid".into(), NodeId::new().to_string()));
        assert!(
            matches!(bad_hash, Err(failure) if failure.code == code::PLUGIN_CONTRACT && failure.message.contains("source hash"))
        );
        let bad_node = composition(reply(
            ContentHash::of(b"source").to_string(),
            "invalid".into(),
        ));
        assert!(
            matches!(bad_node, Err(failure) if failure.code == code::PLUGIN_CONTRACT && failure.message.contains("capability node"))
        );
    }
}
