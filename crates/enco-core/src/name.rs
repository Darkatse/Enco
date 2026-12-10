//! The grammar that plugin and node names share.

/// The naming rule, as messages and argument descriptions state it.
pub(crate) const RULE: &str = "lowercase letters, digits and single hyphens";

/// Whether `name` follows [`RULE`]: nonempty runs of lowercase ASCII letters and digits, joined
/// by single hyphens.
pub(crate) fn follows_rule(name: &str) -> bool {
    name.split('-').all(|part| {
        !part.is_empty()
            && part
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
    })
}
