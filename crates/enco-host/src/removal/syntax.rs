//! The calls that are written in a command, with their words.
//!
//! This is not a shell. It reads what most often decides where a path leads: quotes, variables and
//! the output of commands. Anything else counts as the text it is written as, and what the grammar
//! cannot read is left out.
use super::word::{Character, Part, Word};
use std::ops::Range;
use tree_sitter::{Node, Parser, Tree};

/// The words of each call in `command`, those of a call within another one included.
///
/// The first word of a call is the name of the program, the others are its arguments.
pub(super) fn calls(command: &str) -> Vec<Vec<Word<'_>>> {
    let tree = parse(command);
    let mut calls = Vec::new();
    let mut cursor = tree.walk();
    loop {
        let node = cursor.node();
        if node.kind() == "command" {
            calls.push(words(node, command));
        }
        // In what the grammar cannot read, nothing is certain.
        if !node.is_error() && cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return calls;
            }
        }
    }
}

#[expect(
    clippy::expect_used,
    reason = "the grammar is built in, and a parser that has one always gives a tree"
)]
fn parse(command: &str) -> Tree {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_bash::LANGUAGE.into())
        .expect("the parser takes the built-in grammar");
    parser
        .parse(command, None)
        .expect("nothing stops the parser")
}

/// The words of the call that `node` is.
fn words<'s>(node: Node<'_>, command: &'s str) -> Vec<Word<'s>> {
    let mut cursor = node.walk();
    let arguments = node.children_by_field_name("argument", &mut cursor);
    let nodes = node.child_by_field_name("name").into_iter();
    let nodes: Vec<_> = nodes.chain(arguments).collect();
    // The grammar takes some words apart, such as `$a/$b/c`. With nothing between them they are one.
    let words = nodes.chunk_by(|node, next| node.end_byte() == next.start_byte());
    words.map(|nodes| word(nodes, command)).collect()
}

/// The word that `nodes` are together.
fn word<'s>(nodes: &[Node<'_>], command: &'s str) -> Word<'s> {
    let start = nodes.first().map_or(0, Node::start_byte);
    let end = nodes.last().map_or(start, Node::end_byte);
    let mut reader = Reader {
        command,
        at: start,
        parts: Vec::new(),
    };
    for node in nodes {
        reader.read(*node, false);
    }
    Word::new(reader.source(start..end), reader.parts)
}

/// Reads one word. What is `quoted` stands in double quotes.
struct Reader<'s> {
    command: &'s str,
    /// The byte of the command up to which it is read.
    at: usize,
    parts: Vec<Part<'s>>,
}

impl<'s> Reader<'s> {
    fn read(&mut self, node: Node<'_>, quoted: bool) {
        self.at = self.at.max(node.start_byte());
        let source = self.source(node.byte_range());
        match node.kind() {
            "command_name" | "concatenation" => self.read_children(node, quoted),
            "string" => self.read_children(node, true),
            "raw_string" => {
                let characters = source.trim_matches('\'').chars();
                characters.for_each(|character| self.push(character, true));
            }
            "simple_expansion" => {
                self.read_variable(quoted);
                self.read_text(node.end_byte(), quoted);
            }
            "expansion" if is_guarded(node) => self.parts.push(Part::Guarded),
            "expansion" => self.parts.push(Part::Variable(source)),
            "command_substitution" => self.parts.push(Part::Output(source)),
            _ => self.read_text(node.end_byte(), quoted),
        }
        self.at = self.at.max(node.end_byte());
    }

    /// The nodes in `node` in order, with the text between them.
    fn read_children(&mut self, node: Node<'_>, quoted: bool) {
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            self.read_text(child.start_byte(), quoted);
            match child.kind() {
                "\"" => self.at = child.end_byte(),
                "$" => self.read_variable(quoted),
                _ => self.read(child, quoted),
            }
        }
        self.read_text(node.end_byte(), quoted);
    }

    /// The `$` that is next, with the name behind it.
    ///
    /// The grammar does not always keep the two together: in `$a/$b/c` it leaves the second `$` by
    /// itself and gives the name to the next node. So the name is read here, not taken from a node.
    fn read_variable(&mut self, quoted: bool) {
        let start = self.at;
        let name = name_length(self.source(start + 1..self.command.len()));
        let end = start + 1 + name;
        if name == 0 {
            return self.read_text(end, quoted);
        }
        self.parts.push(Part::Variable(self.source(start..end)));
        self.at = end;
    }

    /// The text up to the byte `end`, as far as it is not read yet.
    fn read_text(&mut self, end: usize, quoted: bool) {
        let mut characters = self.source(self.at..end).chars().peekable();
        while let Some(character) = characters.next() {
            // A backslash quotes what follows it, in double quotes only what has a meaning there.
            let escaped = characters.next_if(|next| {
                character == '\\' && (!quoted || matches!(next, '$' | '`' | '"' | '\\' | '\n'))
            });
            match escaped {
                // It joins the lines it stands between.
                Some('\n') => {}
                Some(escaped) => self.push(escaped, true),
                None => self.push(character, quoted),
            }
        }
        self.at = self.at.max(end);
    }

    fn push(&mut self, value: char, quoted: bool) {
        let character = Character { value, quoted };
        self.parts.push(Part::Character(character));
    }

    fn source(&self, range: Range<usize>) -> &'s str {
        self.command.get(range).unwrap_or_default()
    }
}

/// Whether the variable in braces that `node` is has a guard against an empty value.
fn is_guarded(node: Node<'_>) -> bool {
    let operator = node.child_by_field_name("operator");
    match operator.map(|operator| operator.kind()) {
        Some(":?") => true,
        // In `${name:-}` the default is empty as well.
        Some(":-" | ":=") => node.named_child_count() > 1,
        // With `-` or `=` alone, an empty value stays empty.
        _ => false,
    }
}

/// How long the name is that `text`, which stands behind a `$`, starts with; 0 when there is none.
///
/// A digit is a name by itself, and so are the signs that name something, as in `$@`.
fn name_length(text: &str) -> usize {
    if text.starts_with(|first: char| first.is_ascii_digit() || "@*#?-$!".contains(first)) {
        return 1;
    }
    let end = text.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'));
    end.unwrap_or(text.len())
}
