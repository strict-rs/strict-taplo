//! Cursor queries of a TOML document.

use itertools::process_results;
use taplo::dom::KeyOrIndex;
use taplo::dom::Keys;
use taplo::dom::Node;
use taplo::dom::node::Key;
use taplo::rowan::CursorError;
use taplo::rowan::Direction;
use taplo::rowan::RangeError;
use taplo::rowan::TextRange;
use taplo::rowan::TextSize;
use taplo::rowan::TokenAtOffset;
use taplo::syntax::SyntaxElement;
use taplo::syntax::SyntaxKind;
use taplo::syntax::SyntaxNode;
use taplo::syntax::SyntaxToken;
use taplo::syntax::kind::ARRAY;
use taplo::syntax::kind::BRACE_END;
use taplo::syntax::kind::BRACKET_END;
use taplo::syntax::kind::BRACKET_START;
use taplo::syntax::kind::COMMENT;
use taplo::syntax::kind::ENTRY;
use taplo::syntax::kind::EQ;
use taplo::syntax::kind::IDENT;
use taplo::syntax::kind::INLINE_TABLE;
use taplo::syntax::kind::KEY;
use taplo::syntax::kind::MULTI_LINE_STRING_LITERAL;
use taplo::syntax::kind::NEWLINE;
use taplo::syntax::kind::ROOT;
use taplo::syntax::kind::STRING_LITERAL;
use taplo::syntax::kind::TABLE_ARRAY_HEADER;
use taplo::syntax::kind::TABLE_HEADER;
use taplo::syntax::kind::VALUE;
use taplo::syntax::kind::WHITESPACE;
use taplo::util::try_join_ranges;

/// Cursor-relative syntactic and semantic facts for one TOML document.
#[derive(Debug, Default)]
pub struct Query {
  /// The offset the query was made for.
  pub offset: TextSize,
  /// Before the cursor.
  pub before: Option<PositionInfo>,
  /// After the cursor.
  pub after:  Option<PositionInfo>,
}

impl Query {
  /// Query a DOM root with the given cursor offset.
  ///
  /// Syntaxless/non-root DOM values and offsets outside the syntax tree produce an empty query.
  ///
  /// # Errors
  ///
  /// Returns [`RangeError`] when Rowan cannot resolve the tokens at the cursor, including
  /// [`RangeError::Cursor`] when a step through the syntax tree fails.
  pub fn at(root: &Node, offset: TextSize) -> Result<Self, RangeError> {
    let Some(syntax) = root.syntax().cloned().and_then(SyntaxElement::into_node) else {
      return Ok(Self {
        offset,
        ..Self::default()
      });
    };
    if syntax.kind() != ROOT || offset > syntax.text_range().end() {
      return Ok(Self {
        offset,
        ..Self::default()
      });
    }

    let before = match offset.checked_sub(TextSize::from(1)) {
      Some(previous_offset) => Self::position_info_at(root, &syntax, previous_offset)?,
      None => None,
    };
    let after = if offset >= syntax.text_range().end() {
      None
    } else {
      Self::position_info_at(root, &syntax, offset)?
    };
    Ok(Self {
      offset,
      before,
      after,
    })
  }

  /// Resolve the syntax token and narrowest semantic node at one valid source offset.
  fn position_info_at(root: &Node, syntax: &SyntaxNode, offset: TextSize) -> Result<Option<PositionInfo>, RangeError> {
    let token = match syntax.try_token_at_offset(offset)? {
      TokenAtOffset::None => return Ok(None),
      TokenAtOffset::Single(single) => single,
      TokenAtOffset::Between(_, right) => right,
    };

    Ok(Some(PositionInfo {
      syntax:   token,
      dom_node: root
        .flat_iter()
        .filter(|entry| full_range(&entry.0, &entry.1).is_some_and(|range| range.contains(offset)))
        .max_by_key(|entry| entry.0.len()),
    }))
  }

  /// Select the first cursor-adjacent position matching `predicate`, preferring `before`.
  #[must_use]
  pub fn first_matching(&self, predicate: impl Fn(&PositionInfo) -> bool) -> Option<&PositionInfo> {
    self
      .before
      .as_ref()
      .filter(|position| predicate(position))
      .or_else(|| self.after.as_ref().filter(|position| predicate(position)))
  }

  /// Return whether the cursor lies inside a standard table header.
  ///
  /// # Errors
  ///
  /// Returns [`CursorError`] when Rowan cannot step to one of the header's brackets.
  pub fn in_table_header(&self) -> Result<bool, CursorError> {
    self.in_header(TABLE_HEADER, 0)
  }

  /// Return whether the cursor lies inside an array-of-tables header.
  ///
  /// # Errors
  ///
  /// Returns [`CursorError`] when Rowan cannot step to one of the header's brackets.
  pub fn in_table_array_header(&self) -> Result<bool, CursorError> {
    self.in_header(TABLE_ARRAY_HEADER, 1)
  }

  /// Return whether the cursor lies between a matched header's brackets.
  fn in_header(&self, header_kind: SyntaxKind, opening_bracket_index: usize) -> Result<bool, CursorError> {
    let Some(before) = self.before.as_ref() else {
      return Ok(false);
    };
    let Some(after) = self.after.as_ref() else {
      return Ok(false);
    };
    let Some(header_syntax) = before.syntax.parent_ancestors().find(|syntax| syntax.kind() == header_kind) else {
      return Ok(false);
    };
    if !after.syntax.parent_ancestors().any(|ancestor| ancestor == header_syntax) {
      return Ok(false);
    }
    let opening_bracket = process_results(header_syntax.try_children_with_tokens(), |elements| {
      elements
        .filter(|element| element.kind() == BRACKET_START)
        .filter_map(SyntaxElement::into_token)
        .nth(opening_bracket_index)
    })?;
    let Some(bracket_start) = opening_bracket else {
      return Ok(false);
    };
    let Some(bracket_end) = first_child_token(&header_syntax, BRACKET_END)? else {
      return Ok(false);
    };
    Ok(
      (before.syntax == bracket_start || before.syntax.text_range().start() >= bracket_start.text_range().end())
        && (after.syntax == bracket_end || after.syntax.text_range().end() <= bracket_end.text_range().start()),
    )
  }

  /// Return the key syntax of the cursor's nearest table header.
  ///
  /// # Errors
  ///
  /// Returns [`CursorError`] when Rowan cannot step to the header's key.
  pub fn header_key(&self) -> Result<Option<SyntaxNode>, CursorError> {
    let Some(header_syntax) = self.before.as_ref().and_then(|before| enclosing_header(&before.syntax)) else {
      return Ok(None);
    };
    first_key(&header_syntax)
  }

  /// Return the key syntax of the cursor's nearest entry.
  ///
  /// # Errors
  ///
  /// Returns [`CursorError`] when Rowan cannot step to the entry's key.
  pub fn entry_key(&self) -> Result<Option<SyntaxNode>, CursorError> {
    self.entry_child(KEY)
  }

  /// Return the value syntax of the cursor's nearest entry.
  ///
  /// # Errors
  ///
  /// Returns [`CursorError`] when Rowan cannot step to the entry's value.
  pub fn entry_value(&self) -> Result<Option<SyntaxNode>, CursorError> {
    self.entry_child(VALUE)
  }

  /// Find a child of the cursor's nearest entry.
  fn entry_child(&self, kind: SyntaxKind) -> Result<Option<SyntaxNode>, CursorError> {
    let Some(position) = self.before.as_ref().or(self.after.as_ref()) else {
      return Ok(None);
    };
    let Some(entry) = position.syntax.parent_ancestors().find(|ancestor| ancestor.kind() == ENTRY) else {
      return Ok(None);
    };
    entry.first_child_by_kind(|child_kind| child_kind == kind)
  }

  /// Return an identifier token's zero-based segment index within its table header.
  ///
  /// # Errors
  ///
  /// Returns [`CursorError`] when Rowan cannot step to one of the header's key segments.
  pub fn header_identifier_index(token: &SyntaxToken) -> Result<Option<usize>, CursorError> {
    if token.kind() != IDENT {
      return Ok(None);
    }
    let Some(header) = enclosing_header(token) else {
      return Ok(None);
    };
    let Some(key) = first_key(&header)? else {
      return Ok(None);
    };
    process_results(key.try_descendants_with_tokens(), |elements| {
      elements
        .filter_map(SyntaxElement::into_token)
        .filter(|candidate| candidate.kind() == IDENT)
        .position(|candidate| candidate == *token)
    })
  }

  /// Resolve the table or array-table that semantically contains the cursor.
  ///
  /// # Errors
  ///
  /// Returns [`CursorError`] when Rowan cannot step to a preceding header or its key.
  pub fn parent_table_or_array_table(&self, root: &Node) -> Result<(Keys, Node), CursorError> {
    let cursor_syntax = match self.before.as_ref().or(self.after.as_ref()) {
      Some(position) => position.syntax.clone(),
      None => return Ok((Keys::empty(), root.clone())),
    };

    let Some(root_syntax) = root.syntax().and_then(|syntax| syntax.as_node()) else {
      return Ok((Keys::empty(), root.clone()));
    };
    let last_header = process_results(root_syntax.try_descendants(), |descendants| {
      descendants
        .skip(1)
        .filter(|node| matches!(node.kind(), TABLE_HEADER | TABLE_ARRAY_HEADER))
        .take_while(|node| node.text_range().end() <= cursor_syntax.text_range().end())
        .last()
    })?;

    let Some(header) = last_header else {
      return Ok((Keys::empty(), root.clone()));
    };

    let Some(key_syntax) = first_key(&header)? else {
      return Ok((Keys::empty(), root.clone()));
    };
    let keys = Keys::from_syntax(&key_syntax.into())?;
    let Some(node) = root.path(&keys) else {
      return Ok((Keys::empty(), root.clone()));
    };

    Ok((keys, node))
  }

  /// Return whether the cursor is on a line containing only trivia.
  ///
  /// # Errors
  ///
  /// Returns [`CursorError`] when Rowan cannot step to a neighbouring element of the line.
  pub fn empty_line(&self) -> Result<bool, CursorError> {
    let before_syntax = match self.before.as_ref() {
      Some(position) => &position.syntax,
      None => return Ok(true),
    };

    if let Some(after) = self.after.as_ref()
      && (!matches!(after.syntax.kind(), WHITESPACE | NEWLINE) || !reaches_line_boundary(&after.syntax, Direction::Next)?)
    {
      return Ok(false);
    }

    reaches_line_boundary(before_syntax, Direction::Prev)
  }

  /// Return whether the cursor lies inside an entry key.
  ///
  /// # Errors
  ///
  /// Returns [`CursorError`] when Rowan cannot step to the entry's key.
  pub fn in_entry_keys(&self) -> Result<bool, CursorError> {
    Ok(self.entry_key()?.is_some_and(|key| key.text_range().contains(self.offset)))
  }

  /// Return whether the cursor's entry contains an equals sign before its value.
  ///
  /// # Errors
  ///
  /// Returns [`CursorError`] when Rowan cannot step to the entry's key or the elements after it.
  pub fn entry_has_eq(&self) -> Result<bool, CursorError> {
    let Some(key_syntax) = self.entry_key()? else {
      return Ok(false);
    };

    process_results(key_syntax.try_siblings_with_tokens(Direction::Next), |siblings| {
      siblings
        .skip(1)
        .find_map(|sibling| match sibling.kind() {
          EQ => Some(true),
          WHITESPACE => None,
          _ => Some(false),
        })
        .unwrap_or(false)
    })
  }

  /// Return whether the cursor lies in or immediately after an entry value.
  ///
  /// # Errors
  ///
  /// Returns [`CursorError`] when Rowan cannot step to the entry's value or the elements before the
  /// cursor.
  pub fn in_entry_value(&self) -> Result<bool, CursorError> {
    // We are inside the value even if the cursor is right after it.
    let in_value = self
      .entry_value()?
      .is_some_and(|value_syntax| value_syntax.text_range().contains_inclusive(self.offset));

    if in_value {
      return Ok(true);
    }

    let syntax = match self.before.as_ref().or(self.after.as_ref()) {
      Some(position) => &position.syntax,
      None => return Ok(false),
    };

    process_results(syntax.try_siblings_with_tokens(Direction::Prev), |mut siblings| {
      siblings
        .find_map(|sibling| match sibling.kind() {
          EQ => Some(true),
          WHITESPACE | COMMENT | NEWLINE => None,
          _ => Some(false),
        })
        .unwrap_or(false)
    })
  }

  /// Return whether the cursor's entry value uses literal-string quoting.
  ///
  /// # Errors
  ///
  /// Returns [`CursorError`] when Rowan cannot step to the entry's value or its tokens.
  pub fn is_single_quote_value(&self) -> Result<bool, CursorError> {
    let Some(value_syntax) = self.entry_value()? else {
      return Ok(false);
    };
    process_results(value_syntax.try_descendants_with_tokens(), |mut elements| {
      elements.any(|element| matches!(element.kind(), STRING_LITERAL | MULTI_LINE_STRING_LITERAL))
    })
  }

  #[must_use]
  /// Return whether the cursor is nested inside an inline table or array.
  pub fn is_inline(&self) -> bool {
    let syntax = match self.before.as_ref().or(self.after.as_ref()) {
      Some(position) => &position.syntax,
      None => return false,
    };

    syntax
      .parent_ancestors()
      .any(|ancestor| matches!(ancestor.kind(), INLINE_TABLE | ARRAY))
  }

  /// Return whether the cursor lies before the end of an inline table.
  ///
  /// # Errors
  ///
  /// Returns [`CursorError`] when Rowan cannot step to the inline table's closing brace.
  pub fn in_inline_table(&self) -> Result<bool, CursorError> {
    self.before_container_end(INLINE_TABLE, BRACE_END)
  }

  /// Return whether the cursor lies before the end of an array.
  ///
  /// # Errors
  ///
  /// Returns [`CursorError`] when Rowan cannot step to the array's closing bracket.
  pub fn in_array(&self) -> Result<bool, CursorError> {
    self.before_container_end(ARRAY, BRACKET_END)
  }

  /// Return whether the cursor is within a container and before its closing token.
  fn before_container_end(&self, container_kind: SyntaxKind, closing_kind: SyntaxKind) -> Result<bool, CursorError> {
    let Some(syntax) = self.before.as_ref().or(self.after.as_ref()).map(|position| &position.syntax) else {
      return Ok(false);
    };
    let Some(parent) = syntax.parent() else {
      return Ok(false);
    };
    if parent.kind() != container_kind {
      return Ok(false);
    }
    Ok(first_child_token(&parent, closing_kind)?.is_none_or(|closing| self.offset <= closing.text_range().start()))
  }

  /// Decode the cursor's nearest entry key path.
  ///
  /// # Errors
  ///
  /// Returns [`CursorError`] when Rowan cannot step to the entry's key or its segments.
  pub fn entry_keys(&self) -> Result<Keys, CursorError> {
    decoded_keys(self.entry_key()?)
  }

  /// Decode the cursor's nearest header key path.
  ///
  /// # Errors
  ///
  /// Returns [`CursorError`] when Rowan cannot step to the header's key or its segments.
  pub fn header_keys(&self) -> Result<Keys, CursorError> {
    decoded_keys(self.header_key()?)
  }

  #[must_use]
  /// Return the narrowest semantic DOM node covering the cursor.
  pub fn dom_node(&self) -> Option<&(Keys, Node)> {
    self
      .before
      .as_ref()
      .and_then(|position| position.dom_node.as_ref())
      .or_else(|| self.after.as_ref().and_then(|position| position.dom_node.as_ref()))
  }
}

/// Transform the lookup keys to account for arrays of tables and arrays.
///
/// It appends an index after each array so that we get the item type
/// during lookups.
#[must_use]
pub fn lookup_keys(root: Node, keys: &Keys) -> Keys {
  let mut node = Some(root);
  let mut new_keys = Keys::empty();

  for key in keys.iter().cloned() {
    node = node.and_then(|current| current.get(&key));
    new_keys = new_keys.join(key);
    if let Some(arr) = node.as_ref().and_then(Node::as_array) {
      new_keys = new_keys.join(arr.items().len().saturating_sub(1));
    }
  }

  new_keys
}

/// Syntax and semantic DOM state at one side of a cursor.
#[derive(Debug, Clone)]
pub struct PositionInfo {
  /// The narrowest syntax element that contains the position.
  pub syntax:   SyntaxToken,
  /// The narrowest node that covers the position.
  pub dom_node: Option<(Keys, Node)>,
}

/// Return the nearest table or array-of-tables header that encloses a token.
fn enclosing_header(token: &SyntaxToken) -> Option<SyntaxNode> {
  token
    .parent_ancestors()
    .find(|ancestor| matches!(ancestor.kind(), TABLE_HEADER | TABLE_ARRAY_HEADER))
}

/// Return the first key node at or beneath a header.
fn first_key(header: &SyntaxNode) -> Result<Option<SyntaxNode>, CursorError> {
  process_results(header.try_descendants(), |mut descendants| {
    descendants.find(|node| node.kind() == KEY)
  })
}

/// Return the first direct child of one kind when it is a token.
fn first_child_token(parent: &SyntaxNode, token_kind: SyntaxKind) -> Result<Option<SyntaxToken>, CursorError> {
  let element = parent
    .try_children_with_tokens()
    .by_kind(|kind| kind == token_kind)
    .next()
    .transpose()?;
  Ok(element.and_then(SyntaxElement::into_token))
}

/// Decode an optional key node, treating an absent key as the empty path.
fn decoded_keys(key: Option<SyntaxNode>) -> Result<Keys, CursorError> {
  key.map_or_else(|| Ok(Keys::empty()), |key_syntax| Keys::from_syntax(&key_syntax.into()))
}

/// Return whether traversing trivia in one direction reaches a line boundary before content.
fn reaches_line_boundary(syntax: &SyntaxToken, direction: Direction) -> Result<bool, CursorError> {
  process_results(syntax.try_siblings_with_tokens(direction), |mut siblings| {
    siblings
      .find_map(|sibling| match sibling.kind() {
        NEWLINE => Some(true),
        WHITESPACE | COMMENT => None,
        _ => Some(false),
      })
      .unwrap_or(true)
  })
}

/// Join a semantic node's key and value ranges into its complete source range.
#[allow(
  clippy::single_call_fn,
  reason = "the name states that a semantic node's cursor extent spans its owning key as well as its value, a rule the narrowest-node \
            filter would otherwise bury in a chained range join"
)]
fn full_range(keys: &Keys, node: &Node) -> Option<TextRange> {
  let Some(last_key) = keys.iter().filter_map(KeyOrIndex::as_key).next_back().map(Key::text_ranges) else {
    return try_join_ranges(node.text_ranges(true));
  };

  try_join_ranges(last_key.chain(node.text_ranges(true)))
}

#[cfg(test)]
mod tests {
  use std::fmt::Debug;
  use std::num::TryFromIntError;

  use itertools::process_results;
  use strict_test_support::OptionFailure;
  use strict_test_support::ResultFailure;
  use strict_test_support::ensure_ok;
  use strict_test_support::ensure_some;
  use strict_test_support::ensure_that;
  use taplo::dom::Node;
  use taplo::parser;
  use taplo::parser::ParseFailure;
  use taplo::rowan::CursorError;
  use taplo::rowan::RangeError;
  use taplo::rowan::TextSize;
  use taplo::rowan::TokenAtOffset;
  use taplo::syntax::SyntaxElement;
  use taplo::syntax::SyntaxKind;
  use taplo::syntax::kind::BOOL;
  use taplo::syntax::kind::IDENT;
  use taplo::syntax::kind::INTEGER;
  use taplo::syntax::kind::PERIOD;
  use thiserror::Error;

  use super::Query;
  use super::lookup_keys;

  /// Native failures while locating a cursor in a parsed fixture.
  #[derive(Debug, Error)]
  enum QueryFixtureFailure {
    /// Lossless syntax construction failed.
    #[error(transparent)]
    Parse(#[from] ResultFailure<ParseFailure>),
    /// The syntax tree could not be navigated while its DOM was constructed.
    #[error(transparent)]
    Dom(#[from] ResultFailure<CursorError>),
    /// The cursor query could not be resolved.
    #[error(transparent)]
    Query(#[from] ResultFailure<RangeError>),
    /// The fragment or checked offset was absent.
    #[error(transparent)]
    Offset(#[from] OptionFailure<usize>),
    /// The located byte offset exceeded Rowan's coordinate type.
    #[error(transparent)]
    Coordinate(#[from] ResultFailure<TryFromIntError>),
  }

  /// Parse one source fixture into its tolerant DOM.
  fn dom(source: &str) -> Result<Node, QueryFixtureFailure> {
    let parsed = ensure_ok(parser::parse(source), "the query fixture tree must build")?;
    Ok(ensure_ok(parsed.into_dom(), "the query fixture DOM must build")?)
  }

  /// Query one source at a checked offset relative to a unique fragment.
  fn query_fixture(source: &str, fragment: &str, relative: usize) -> Result<(Node, Query), QueryFixtureFailure> {
    let fragment_start = ensure_some(source.find(fragment), "the query fixture fragment must exist")?;
    let offset = ensure_some(
      fragment_start.checked_add(relative),
      "the query fixture offset must remain representable",
    )?;
    let raw = ensure_ok(u32::try_from(offset), "the query fixture offset must fit Rowan coordinates")?;
    let root = dom(source)?;
    let query = ensure_ok(Query::at(&root, TextSize::from(raw)), "the query fixture cursor must resolve")?;
    Ok((root, query))
  }

  #[test]
  fn cursor_selection_prefers_before_then_falls_back_after() -> Result<(), impl Debug> {
    let before = query_fixture("key = 1\n", "key", 3);
    let after = query_fixture(" key = 1\n", "key", 0);
    ensure_that(
      (before, after),
      "cursor selection must prefer a matching before token and otherwise try after",
      |observed| {
        observed.0.as_ref().is_ok_and(|fixture| {
          fixture
            .1
            .first_matching(|position| position.syntax.kind() == IDENT)
            .is_some_and(|position| position.syntax.text() == "key")
        }) && observed.1.as_ref().is_ok_and(|fixture| {
          fixture
            .1
            .before
            .as_ref()
            .is_some_and(|position| position.syntax.kind() != IDENT)
            && fixture
              .1
              .first_matching(|position| position.syntax.kind() == IDENT)
              .is_some_and(|position| position.syntax.text() == "key")
            && fixture.1.first_matching(|position| position.syntax.kind() == BOOL).is_none()
        })
      },
    )
    .map(drop)
    .map_err(Box::new)
  }

  #[test]
  fn entry_lookup_and_header_identifier_index_are_total() -> Result<(), impl Debug> {
    let entry = query_fixture("alpha = 1\n", "1", 0);
    let header = query_fixture("[alpha.beta]\n", "beta", 1);
    ensure_that(
      (entry, header),
      "entry children and header segment indices must preserve syntax kinds and reject unrelated tokens",
      |observed| {
        let Ok(ref entry_fixture) = observed.0 else {
          return false;
        };
        let Ok(ref header_fixture) = observed.1 else {
          return false;
        };
        let Some(entry_syntax) = entry_fixture.0.syntax().and_then(|syntax| syntax.as_node()) else {
          return false;
        };
        let Ok(entry_tokens) = entry_syntax.try_token_at_offset(TextSize::from(1)) else {
          return false;
        };
        let Some(header_syntax) = header_fixture.0.syntax().and_then(|syntax| syntax.as_node()) else {
          return false;
        };
        let header_period = process_results(header_syntax.try_descendants_with_tokens(), |elements| {
          elements
            .filter_map(SyntaxElement::into_token)
            .find(|token| token.kind() == PERIOD)
        });
        matches!(entry_fixture.1.entry_key(), Ok(Some(ref key)) if key.kind() == SyntaxKind::KEY)
          && entry_fixture.1.entry_keys().is_ok_and(|keys| keys.to_string() == "alpha")
          && matches!(entry_fixture.1.entry_value(), Ok(Some(ref value))
            if value.kind() == SyntaxKind::VALUE && value.to_string().trim() == "1")
          && entry_fixture
            .1
            .first_matching(|position| position.syntax.kind() == INTEGER)
            .is_some()
          && matches!(entry_tokens, TokenAtOffset::Single(ref token) | TokenAtOffset::Between(_, ref token)
            if token.kind() == IDENT && Query::header_identifier_index(token) == Ok(None))
          && header_fixture
            .1
            .first_matching(|position| position.syntax.text() == "beta")
            .is_some_and(|position| Query::header_identifier_index(&position.syntax) == Ok(Some(1)))
          && matches!(header_period, Ok(Some(ref period)) if Query::header_identifier_index(period) == Ok(None))
          && header_fixture.1.entry_key() == Ok(None)
          && header_fixture.1.entry_value() == Ok(None)
      },
    )
    .map(drop)
    .map_err(Box::new)
  }

  #[test]
  fn syntaxless_and_out_of_range_queries_return_empty_fallbacks() -> Result<(), impl Debug> {
    let syntaxless = serde_json::from_value::<Node>(serde_json::json!({ "value": 1 })).map(|root| {
      let resolved = Query::at(&root, TextSize::from(0)).map(|query| {
        let parent = query
          .parent_table_or_array_table(&root)
          .map(|(keys, node)| (keys, serde_json::to_value(&node), node));
        (query, parent)
      });
      (root, resolved)
    });
    let outside = dom("value = 1\n").map(|root| {
      let query = Query::at(&root, TextSize::new(u32::MAX));
      (root, query)
    });
    ensure_that(
      (syntaxless, outside),
      "syntaxless and out-of-range cursors must remain empty with the original parent fallback",
      |observed| {
        let Ok(ref syntaxless_fixture) = observed.0 else {
          return false;
        };
        let Ok(ref resolved) = syntaxless_fixture.1 else {
          return false;
        };
        resolved.0.before.is_none()
          && resolved.0.after.is_none()
          && resolved
            .1
            .as_ref()
            .is_ok_and(|parent| parent.0.is_empty() && parent.1.as_ref().is_ok_and(|value| *value == serde_json::json!({ "value": 1 })))
          && observed.1.as_ref().is_ok_and(|fixture| {
            fixture
              .1
              .as_ref()
              .is_ok_and(|query| query.before.is_none() && query.after.is_none())
          })
      },
    )
    .map(drop)
    .map_err(Box::new)
  }

  #[test]
  fn cursor_predicates_classify_headers_entries_and_quoting_polarities() -> Result<(), impl Debug> {
    let observed = [
      query_fixture("[alpha.beta]\n[[records]]\n", "alpha.beta", 3),
      query_fixture("[alpha.beta]\n[[records]]\n", "records", 3),
      query_fixture("alpha = 'literal'\n", "alpha", 3),
      query_fixture("alpha = 'literal'\n", "'literal'", 5),
      query_fixture("alpha = \"basic\"\n", "\"basic\"", 4),
      query_fixture("alpha", "alpha", 3),
    ];
    ensure_that(
      observed,
      "cursor predicates must distinguish table kinds, entry positions, assignment and string quoting",
      |fixtures| {
        let [ref table, ref array, ref key, ref literal, ref basic, ref incomplete] = *fixtures;
        table.as_ref().is_ok_and(|fixture| {
          fixture.1.in_table_header() == Ok(true)
            && fixture.1.in_table_array_header() == Ok(false)
            && fixture.1.header_keys().is_ok_and(|keys| keys.to_string() == "alpha.beta")
            && fixture.1.entry_key() == Ok(None)
        }) && array.as_ref().is_ok_and(|fixture| {
          fixture.1.in_table_header() == Ok(false)
            && fixture.1.in_table_array_header() == Ok(true)
            && fixture.1.header_keys().is_ok_and(|keys| keys.to_string() == "records")
        }) && key.as_ref().is_ok_and(|fixture| {
          fixture.1.in_entry_keys() == Ok(true)
            && fixture.1.entry_has_eq() == Ok(true)
            && fixture.1.in_entry_value() == Ok(false)
            && fixture.1.is_single_quote_value() == Ok(true)
        }) && literal.as_ref().is_ok_and(|fixture| {
          fixture.1.in_entry_keys() == Ok(false)
            && fixture.1.in_entry_value() == Ok(true)
            && fixture.1.is_single_quote_value() == Ok(true)
            && fixture.1.dom_node().is_some()
        }) && basic
          .as_ref()
          .is_ok_and(|fixture| fixture.1.in_entry_value() == Ok(true) && fixture.1.is_single_quote_value() == Ok(false))
          && incomplete
            .as_ref()
            .is_ok_and(|fixture| fixture.1.in_entry_keys() == Ok(true) && fixture.1.entry_has_eq() == Ok(false))
      },
    )
    .map(drop)
    .map_err(Box::new)
  }

  #[test]
  fn line_and_container_queries_preserve_inside_outside_boundaries() -> Result<(), impl Debug> {
    let line_source = "first = 1\n  \nsecond = 2\n";
    let container_source = "table = { nested = 1 }\narray = [ 1 ]\n";
    let observed = [
      query_fixture(line_source, "  \n", 1),
      query_fixture(line_source, "first", 2),
      query_fixture(container_source, "{ ", 1),
      query_fixture(container_source, "}\n", 1),
      query_fixture(container_source, "[ ", 1),
      query_fixture(container_source, "]\n", 1),
    ];
    ensure_that(
      observed,
      "line and container queries must distinguish trivia, content, interiors and post-closing positions",
      |fixtures| {
        let [ref blank, ref content, ref inline, ref after_inline, ref array, ref after_array] = *fixtures;
        blank.as_ref().is_ok_and(|fixture| fixture.1.empty_line() == Ok(true))
          && content.as_ref().is_ok_and(|fixture| fixture.1.empty_line() == Ok(false))
          && inline
            .as_ref()
            .is_ok_and(|fixture| fixture.1.is_inline() && fixture.1.in_inline_table() == Ok(true) && fixture.1.in_array() == Ok(false))
          && after_inline
            .as_ref()
            .is_ok_and(|fixture| fixture.1.in_inline_table() == Ok(false))
          && array
            .as_ref()
            .is_ok_and(|fixture| fixture.1.is_inline() && fixture.1.in_inline_table() == Ok(false) && fixture.1.in_array() == Ok(true))
          && after_array.as_ref().is_ok_and(|fixture| fixture.1.in_array() == Ok(false))
      },
    )
    .map(drop)
    .map_err(Box::new)
  }

  #[test]
  fn parent_and_lookup_paths_preserve_table_and_array_semantics() -> Result<(), impl Debug> {
    let table_source = "root = 0\n[parent]\nvalue = 1\n";
    let parent = query_fixture(table_source, "value", 3).map(|fixture| {
      let parent = fixture
        .1
        .parent_table_or_array_table(&fixture.0)
        .map(|(keys, node)| (keys, serde_json::to_value(&node), node));
      (fixture, parent)
    });
    let lookup_path = |fixture: &(Node, Query)| {
      fixture
        .1
        .entry_keys()
        .map(|keys| lookup_keys(fixture.0.clone(), &keys).to_string())
    };
    let root = query_fixture(table_source, "root", 2);
    let arrays = [
      query_fixture("items = [{ name = \"first\" }, { name = \"second\" }]\n", "items", 2),
      query_fixture("items = []\n", "items", 2),
      query_fixture("name = \"value\"\n", "name", 2),
    ];
    ensure_that(
      (parent, root, arrays),
      "parent and schema lookup paths must preserve table ownership and concrete or prospective array indices",
      |observed| {
        let [ref populated, ref empty, ref scalar] = observed.2;
        let Ok(ref parent_fixture) = observed.0 else {
          return false;
        };
        let Ok(ref owner) = parent_fixture.1 else {
          return false;
        };
        owner.0.to_string() == "parent"
          && owner.1.as_ref().is_ok_and(|value| *value == serde_json::json!({ "value": 1 }))
          && observed.1.as_ref().is_ok_and(|fixture| {
            fixture
              .1
              .parent_table_or_array_table(&fixture.0)
              .is_ok_and(|root_owner| root_owner.0.is_empty())
          })
          && populated
            .as_ref()
            .is_ok_and(|fixture| lookup_path(fixture).is_ok_and(|path| path == "items.1"))
          && empty
            .as_ref()
            .is_ok_and(|fixture| lookup_path(fixture).is_ok_and(|path| path == "items.0"))
          && scalar
            .as_ref()
            .is_ok_and(|fixture| lookup_path(fixture).is_ok_and(|path| path == "name"))
      },
    )
    .map(drop)
    .map_err(Box::new)
  }
}
