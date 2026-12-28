//! Source-preserving TOML formatting.
//!
//! The formatting can be done on documents that might
//! contain invalid syntax. In that case the invalid part is skipped.

use std::cmp;
use std::collections::VecDeque;
use std::iter::FromIterator;
use std::iter::repeat_n;
use std::mem::take;
use std::ops::Range;
use std::rc::Rc;

use itertools::Itertools as _;
use itertools::process_results;
use rowan::CursorError;
use rowan::GreenNode;
use rowan::NodeOrToken;
use rowan::TextRange;
#[cfg(feature = "schema")]
use schemars::JsonSchema;
#[cfg(feature = "serde")]
use serde::Deserialize;
#[cfg(feature = "serde")]
use serde::Serialize;

use self::macros::parse_option_value;
use crate::dom;
use crate::dom::Keys;
use crate::dom::Node;
use crate::parser::Diagnostic as ParseDiagnostic;
use crate::parser::ParseFailure;
use crate::parser::parse;
use crate::syntax::SyntaxElement;
use crate::syntax::SyntaxNode;
use crate::syntax::SyntaxToken;
use crate::syntax::kind::ARRAY;
use crate::syntax::kind::BRACE_END;
use crate::syntax::kind::BRACE_START;
use crate::syntax::kind::BRACKET_END;
use crate::syntax::kind::BRACKET_START;
use crate::syntax::kind::COMMA;
use crate::syntax::kind::COMMENT;
use crate::syntax::kind::ENTRY;
use crate::syntax::kind::INLINE_TABLE;
use crate::syntax::kind::KEY;
use crate::syntax::kind::NEWLINE;
use crate::syntax::kind::ROOT;
use crate::syntax::kind::TABLE_ARRAY_HEADER;
use crate::syntax::kind::TABLE_HEADER;
use crate::syntax::kind::VALUE;
use crate::syntax::kind::WHITESPACE;
use crate::util::overlaps;

#[macro_use]
/// Formatter option type generation and textual update parsing.
mod macros;

#[derive(Debug, Clone, Default)]
/// Scoped formatter options based on text ranges.
pub struct ScopedOptions(
  /// Ordered source ranges paired with the partial options active inside each range.
  Vec<(TextRange, OptionsIncomplete)>,
);

impl FromIterator<(TextRange, OptionsIncomplete)> for ScopedOptions {
  fn from_iter<T: IntoIterator<Item = (TextRange, OptionsIncomplete)>>(iter: T) -> Self {
    Self(Vec::from_iter(iter))
  }
}

create_options!(
  /// All the formatting options.
  #[derive(Debug, Clone, Eq, PartialEq)]
  #[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
  pub struct Options {
    /// Align entries vertically.
    ///
    /// Entries that have table headers, comments,
    /// or blank lines between them are not aligned.
    pub align_entries: bool,

    /// Align consecutive comments after entries and items vertically.
    ///
    /// This applies to comments that are after entries or array items.
    pub align_comments: bool,

    /// If `align_comments` is true, apply the alignment in cases where
    /// there's only one comment.
    pub align_single_comments: bool,

    /// Put trailing commas for multiline
    /// arrays.
    pub array_trailing_comma: bool,

    /// Automatically expand arrays to multiple lines once they
    /// exceed the configured `column_width`.
    pub array_auto_expand: bool,

    /// Expand values (e.g.) inside inline tables
    /// where possible.
    pub inline_table_expand: bool,

    /// Automatically collapse arrays if they
    /// fit in one line.
    ///
    /// The array won't be collapsed if it
    /// contains a comment.
    pub array_auto_collapse: bool,

    /// Omit whitespace padding inside single-line arrays.
    pub compact_arrays: bool,

    /// Omit whitespace padding inside inline tables.
    pub compact_inline_tables: bool,

    /// Omit whitespace around `=`.
    pub compact_entries: bool,

    /// Target maximum column width after which
    /// arrays are expanded into new lines.
    ///
    /// This is best-effort and might not be accurate.
    pub column_width: usize,

    /// Indent subtables if they come in order.
    pub indent_tables: bool,

    /// Indent entries under tables.
    pub indent_entries: bool,

    /// Indentation to use, should be tabs or spaces
    /// but technically could be anything.
    pub indent_string: String,

    /// Add trailing newline to the source.
    pub trailing_newline: bool,

    /// Alphabetically reorder keys that are not separated by blank lines.
    pub reorder_keys: bool,

    /// Alphabetically reorder array values that are not separated by blank lines.
    pub reorder_arrays: bool,

    /// Alphabetically reorder inline table values.
    pub reorder_inline_tables: bool,

    /// The maximum amount of consecutive blank lines allowed.
    pub allowed_blank_lines: usize,

    /// Use CRLF line endings
    pub crlf: bool,
  }
);

/// Failure to interpret one textual formatter option.
#[derive(Debug, Clone, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum OptionParseError {
  /// The option name is not part of [`Options`].
  #[error("unknown formatting option `{0}`")]
  InvalidOption(String),
  /// The option value cannot be parsed as the option's declared type.
  #[error("invalid value `{input}` for formatting option `{key}`; expected `{expected}`: {reason}")]
  InvalidValue {
    /// Formatter option name.
    key:      String,
    /// Rejected textual value.
    input:    String,
    /// Rust type expected by the option.
    expected: &'static str,
    /// Owned parse-failure explanation.
    reason:   String,
  },
}

/// Typed failure from a source-parsing or path-scoped formatting entry point.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum FormatError {
  /// The source syntax tree could not be constructed.
  #[error(transparent)]
  Parse(#[from] ParseFailure),
  /// A path scope could not be interpreted or queried.
  #[error(transparent)]
  Query(#[from] dom::error::QueryError),
  /// A detached DOM value could not be rendered as TOML.
  #[error(transparent)]
  Render(#[from] dom::RenderError),
  /// Rowan could not step to an element of the syntax tree being formatted.
  #[error("failed to navigate the syntax tree: {0}")]
  Cursor(#[from] CursorError),
}

impl Default for Options {
  fn default() -> Self {
    Self {
      align_entries:         false,
      align_comments:        true,
      align_single_comments: true,
      array_trailing_comma:  true,
      array_auto_expand:     true,
      array_auto_collapse:   true,
      compact_arrays:        true,
      compact_inline_tables: false,
      compact_entries:       false,
      column_width:          80,
      indent_tables:         false,
      indent_entries:        false,
      inline_table_expand:   true,
      trailing_newline:      true,
      allowed_blank_lines:   2,
      indent_string:         "  ".into(),
      reorder_keys:          false,
      reorder_arrays:        false,
      reorder_inline_tables: false,
      crlf:                  false,
    }
  }
}

impl Options {
  /// Return the configured logical line ending.
  const fn newline(&self) -> &'static str {
    if self.crlf { "\r\n" } else { "\n" }
  }

  /// Yield the requested number of line endings, capped by the blank-line policy.
  fn newlines(&self, count: usize) -> impl Iterator<Item = &'static str> {
    repeat_n(self.newline(), usize::min(count, self.allowed_blank_lines.saturating_add(1)))
  }

  /// Return whether the observed trailing-comment count should be aligned.
  const fn should_align_comments(&self, comment_count: usize) -> bool {
    (comment_count != 1 || self.align_single_comments) && self.align_comments
  }
}

#[derive(Debug, Clone)]
/// Formatting state inherited by nested syntax nodes.
struct Context {
  /// Current semantic indentation depth.
  indent_level:    usize,
  /// Whether the surrounding layout requires a multiline representation.
  force_multiline: bool,
  /// Syntax-diagnostic ranges that must be copied without reformatting.
  errors:          Rc<[TextRange]>,
  /// Range-scoped partial option updates.
  scopes:          Rc<ScopedOptions>,
}

impl Default for Context {
  fn default() -> Self {
    Self {
      indent_level:    Default::default(),
      force_multiline: Default::default(),
      errors:          Rc::from([]),
      scopes:          Rc::default(),
    }
  }
}

impl Context {
  /// Update options based on the text range.
  fn update_options(&self, options: &mut Options, range: TextRange) {
    for scoped in &self.scopes.0 {
      if scoped.0.contains_range(range) {
        options.update(scoped.1.clone());
      }
    }
  }

  /// Return whether a syntax range touches a parser diagnostic and must remain source-preserved.
  fn error_at(&self, range: TextRange) -> bool {
    for error_range in self.errors.iter().copied() {
      if overlaps(range, error_range) {
        return true;
      }
    }

    false
  }

  /// Yield one configured indentation unit for each active indentation level.
  fn indent<'o>(&self, opts: &'o Options) -> impl Iterator<Item = &'o str> {
    repeat_n(opts.indent_string.as_ref(), self.indent_level)
  }
}

/// Formats a parsed TOML green tree.
///
/// # Errors
///
/// Returns [`CursorError`] when Rowan cannot allocate the root cursor or cannot step to a syntax
/// element.
#[allow(
  clippy::single_call_fn,
  reason = "the public green-tree entry point formats unrooted green nodes without requiring callers to build a syntax root first"
)]
pub fn format_green(green: GreenNode, options: &Options) -> Result<String, CursorError> {
  format_syntax(&SyntaxNode::try_new_root(green)?, options)
}

/// Parse then format a TOML document, skipping ranges that contain syntax diagnostics.
///
/// # Errors
///
/// Returns [`FormatError::Parse`] when the lossless syntax tree cannot be
/// constructed, or [`FormatError::Cursor`] when Rowan cannot step to a syntax
/// element.
pub fn format(src: &str, options: &Options) -> Result<String, FormatError> {
  let parsed = parse(src)?;

  let context = Context {
    errors: parsed.diagnostics().iter().map(ParseDiagnostic::range).collect(),
    ..Context::default()
  };

  Ok(format_impl(&parsed.into_syntax()?, options, &context)?)
}

/// Formats a parsed TOML syntax tree.
///
/// # Errors
///
/// Returns [`CursorError`] when Rowan cannot step to a syntax element.
#[allow(
  clippy::single_call_fn,
  reason = "the public syntax-tree entry point formats an already-rooted tree and reports only cursor failures"
)]
pub fn format_syntax(node: &SyntaxNode, options: &Options) -> Result<String, CursorError> {
  let mut formatted = format_impl(node, options, &Context::default())?;

  formatted = formatted.trim_end().into();

  if options.trailing_newline {
    formatted += options.newline();
  }

  Ok(formatted)
}

/// Formats a DOM root node with given scopes.
///
/// **This doesn't check errors of the DOM.**
///
/// # Errors
///
/// Returns [`FormatError::Render`] when a detached DOM cannot be represented
/// as TOML, or [`FormatError::Cursor`] when Rowan cannot step to a syntax
/// element.
pub fn format_with_scopes(dom: &Node, options: &Options, errors: &[TextRange], scopes: ScopedOptions) -> Result<String, FormatError> {
  let context = Context {
    scopes: Rc::new(scopes),
    errors: errors.into(),
    ..Context::default()
  };

  let mut formatted = format_dom(dom, options, &context)?;

  formatted = formatted.trim_end().into();

  if options.trailing_newline {
    formatted += options.newline();
  }

  Ok(formatted)
}

/// Format a DOM root with options selected by semantic key paths.
///
/// Each path is resolved against the DOM and its options are applied to every
/// matched node range. The caller supplies syntax-error ranges; this function
/// does not independently reject a DOM that already carries semantic errors.
///
/// # Errors
///
/// Returns [`FormatError::Query`] when a scope is invalid or cannot be queried,
/// [`FormatError::Render`] when a detached DOM cannot be represented as
/// TOML, or [`FormatError::Cursor`] when Rowan cannot step to a syntax
/// element.
#[allow(
  clippy::single_call_fn,
  reason = "the public semantic-path entry point preserves a distinct query-and-render contract for downstream formatters"
)]
pub fn format_with_path_scopes<I, S>(dom: &Node, options: &Options, errors: &[TextRange], scopes: I) -> Result<String, FormatError>
where
  I: IntoIterator<Item = (S, OptionsIncomplete)>,
  S: AsRef<str>,
{
  let mut context = Context {
    errors: errors.into(),
    ..Context::default()
  };

  let mut scoped_ranges = Vec::new();

  for (scope, opts) in scopes {
    let keys: Keys = scope.as_ref().parse()?;
    let matched = dom.find_all_matches(&keys, false)?;

    for (_, node) in matched {
      scoped_ranges.extend(node.text_ranges(true).map(|text_range| (text_range, opts.clone())));
    }
  }

  context.scopes = Rc::new(ScopedOptions::from_iter(scoped_ranges));

  let mut formatted = format_dom(dom, options, &context)?;

  formatted = formatted.trim_end().into();

  if options.trailing_newline {
    formatted += options.newline();
  }

  Ok(formatted)
}

/// Format a syntax root and normalize exactly one configured trailing line ending.
fn format_impl(node: &SyntaxNode, options: &Options, context: &Context) -> Result<String, CursorError> {
  let mut formatted = if node.kind() == ROOT {
    RootFormatter::new(options, context).format(node)?
  } else {
    node.to_string()
  };

  if let Some(without_newline) = formatted.strip_suffix("\r\n").or_else(|| formatted.strip_suffix('\n')) {
    formatted = without_newline.to_owned();
  }

  if options.trailing_newline {
    formatted += options.newline();
  }

  Ok(formatted)
}

/// Format a syntax-backed DOM root, preserving a detached DOM through its TOML representation.
fn format_dom(dom: &Node, options: &Options, context: &Context) -> Result<String, FormatError> {
  dom.syntax().and_then(|syntax| syntax.clone().into_node()).map_or_else(
    || dom.to_toml(false, false).map_err(FormatError::from),
    |syntax| format_impl(&syntax, options, context).map_err(FormatError::from),
  )
}

/// Deferred key/value row used for ordering, width expansion, and vertical alignment.
struct FormattedEntry {
  /// The value node used when an over-width entry must be reformatted as multiline.
  value_syntax: Option<SyntaxNode>,
  /// Rendered key spelling.
  key:          String,
  /// Eagerly normalized key segments used for deterministic ordering.
  cleaned_key:  Vec<String>,
  /// Rendered value text without a trailing comment.
  value:        String,
  /// Optional trailing entry comment.
  comment:      Option<String>,
}

impl FormattedEntry {
  /// Borrow normalized key segments used by ordering implementations.
  fn cleaned_key(&self) -> &[String] {
    &self.cleaned_key
  }

  /// Append the rendered entry to `formatted` using the active separator policy.
  fn append_to(&self, formatted: &mut String, options: &Options) {
    formatted.push_str(&self.key);
    if options.compact_entries {
      formatted.push('=');
    } else {
      formatted.push_str(" = ");
    }
    formatted.push_str(&self.value);
  }
}

impl PartialEq for FormattedEntry {
  fn eq(&self, other: &Self) -> bool {
    self.cleaned_key().eq(other.cleaned_key())
  }
}

impl Eq for FormattedEntry {}

impl PartialOrd for FormattedEntry {
  fn partial_cmp(&self, other: &Self) -> Option<cmp::Ordering> {
    Some(self.cmp(other))
  }
}

impl Ord for FormattedEntry {
  fn cmp(&self, other: &Self) -> cmp::Ordering {
    self.cleaned_key().cmp(other.cleaned_key())
  }
}

/// A rendered formatter value plus its optional trailing comment.
struct FormattedValue {
  /// Rendered TOML text.
  text:             String,
  /// Comment that belongs after the rendered text.
  trailing_comment: Option<String>,
}

impl FormattedValue {
  /// Construct a rendered value.
  const fn new(text: String, trailing_comment: Option<String>) -> Self {
    Self {
      text,
      trailing_comment,
    }
  }

  /// Append the rendered text to `formatted`.
  fn append_to(&self, formatted: &mut String) {
    formatted.push_str(&self.text);
  }

  /// Clone the trailing comment for a parent rendering context.
  fn trailing_comment(&self) -> Option<String> {
    self.trailing_comment.clone()
  }
}

/// Flush deferred document comments using the active indentation and newline policy.
fn flush_comments(comments: &mut Vec<String>, formatted: &mut String, context: &Context, options: &Options) {
  for (index, comment) in take(comments).into_iter().enumerate() {
    if index != 0 {
      *formatted += options.newline();
    }
    formatted.extend(context.indent(options));
    *formatted += &comment;
  }
}

/// Apply table and entry indentation policy for one newly encountered header.
#[allow(
  clippy::single_call_fn,
  reason = "the helper keeps table-prefix history and entry indentation coordinated at the header transition boundary"
)]
fn update_table_indentation(
  context: &mut Context,
  options: &Options,
  header: &SyntaxNode,
  history: &mut Vec<(Keys, usize)>,
) -> Result<(), CursorError> {
  if options.indent_entries && context.indent_level == 0 {
    context.indent_level = 1;
  }

  let Some(key_node) = header.try_first_child()? else {
    return Ok(());
  };
  let key = Keys::from_syntax(&key_node.into())?;
  if options.indent_tables {
    context.indent_level = table_indent_level(history, &key, usize::from(options.indent_entries));
  }
  history.push((key, context.indent_level));
  Ok(())
}

/// Stateful document-root formatter coordinating deferred groups and scoped
/// policy.
struct RootFormatter<'options> {
  /// Repository-level options used to reset each source scope.
  options:           &'options Options,
  /// Rendered document accumulated in source order.
  formatted:         String,
  /// Deferred entries awaiting ordering and alignment.
  entries:           Vec<FormattedEntry>,
  /// Source newlines already represented by deferred content.
  skipped_newlines:  usize,
  /// Deferred comments awaiting indentation context.
  comments:          Vec<String>,
  /// Mutable indentation and parser-error context.
  context:           Context,
  /// Previously encountered table paths and their indentation.
  table_history:     Vec<(Keys, usize)>,
  /// Newlines detached from their original syntax token.
  dangling_newlines: usize,
  /// Options active at the current source element.
  scoped_options:    Options,
}

impl<'options> RootFormatter<'options> {
  /// Construct the state owner for one document.
  #[allow(
    clippy::single_call_fn,
    reason = "the named constructor establishes the document formatter's deferred-group and scoped-option state"
  )]
  fn new(options: &'options Options, context: &Context) -> Self {
    Self {
      options,
      formatted: String::new(),
      entries: Vec::new(),
      skipped_newlines: 0,
      comments: Vec::new(),
      context: context.clone(),
      table_history: Vec::new(),
      dangling_newlines: 0,
      scoped_options: options.clone(),
    }
  }

  /// Format every direct root child and flush deferred state.
  fn format(mut self, root: &SyntaxNode) -> Result<String, CursorError> {
    for step in root.try_children_with_tokens() {
      self.element(step?)?;
    }
    flush_comments(&mut self.comments, &mut self.formatted, &self.context, &self.scoped_options);
    flush_entries(&mut self.entries, &mut self.formatted, &self.scoped_options, &self.context)?;
    Ok(self.formatted)
  }

  /// Format one direct root child or preserve it when it intersects a parser
  /// diagnostic.
  fn element(&mut self, element: SyntaxElement) -> Result<(), CursorError> {
    if self.context.error_at(element.text_range()) {
      self.formatted.push_str(&element.to_string());
      return Ok(());
    }
    let range = element.text_range();
    match element {
      NodeOrToken::Node(node) => self.node(&node, range),
      NodeOrToken::Token(token) => self.token(&token),
    }
  }

  /// Apply the root transition owned by one syntax node.
  fn node(&mut self, node: &SyntaxNode, range: TextRange) -> Result<(), CursorError> {
    match node.kind() {
      TABLE_ARRAY_HEADER | TABLE_HEADER => self.header(node, range),
      ENTRY => self.entry(node, range),
      _ => {
        self.formatted.push_str(&node.to_string());
        Ok(())
      }
    }
  }

  /// Flush a pending entry group and establish one following source-line boundary.
  fn flush_entry_boundary(&mut self) -> Result<(), CursorError> {
    let had_entries = !self.entries.is_empty();
    flush_entries(&mut self.entries, &mut self.formatted, &self.scoped_options, &self.context)?;
    if had_entries {
      self.formatted.push_str(self.scoped_options.newline());
      self.skipped_newlines = 0;
    }
    Ok(())
  }

  /// Flush earlier groups and render one table header.
  fn header(&mut self, header_node: &SyntaxNode, range: TextRange) -> Result<(), CursorError> {
    self.flush_entry_boundary()?;

    self.scoped_options = self.options.clone();
    self.context.update_options(&mut self.scoped_options, range);
    update_table_indentation(&mut self.context, &self.scoped_options, header_node, &mut self.table_history)?;

    let mut header_context = self.context.clone();
    if self.scoped_options.indent_entries {
      header_context.indent_level = header_context.indent_level.saturating_sub(1);
    }
    let had_comments = !self.comments.is_empty();
    flush_comments(&mut self.comments, &mut self.formatted, &header_context, &self.scoped_options);
    if had_comments {
      self.formatted.push_str(self.scoped_options.newline());
      self.skipped_newlines = 0;
    }

    let header = format_table_header(header_node, &self.scoped_options, &header_context)?;
    let trailing_comment = header.trailing_comment();
    if self.scoped_options.indent_tables {
      self.formatted.extend(header_context.indent(&self.scoped_options));
    }
    header.append_to(&mut self.formatted);
    if let Some(comment) = trailing_comment {
      self.formatted.push(' ');
      self.formatted.push_str(&comment);
    }
    Ok(())
  }

  /// Queue one key/value entry after applying its scoped options.
  fn entry(&mut self, entry_node: &SyntaxNode, range: TextRange) -> Result<(), CursorError> {
    self.scoped_options = self.options.clone();
    self.context.update_options(&mut self.scoped_options, range);

    let had_comments = !self.comments.is_empty();
    flush_comments(&mut self.comments, &mut self.formatted, &self.context, &self.scoped_options);
    if had_comments {
      self.formatted.push_str(self.scoped_options.newline());
      self.skipped_newlines = 0;
    }

    self
      .entries
      .push(format_entry(entry_node, &self.scoped_options, &self.context)?);
    self.skipped_newlines = self.skipped_newlines.saturating_add(1);
    Ok(())
  }

  /// Apply one root-level token transition.
  fn token(&mut self, token: &SyntaxToken) -> Result<(), CursorError> {
    match token.kind() {
      NEWLINE => self.newline(token),
      COMMENT => self.comment(token),
      WHITESPACE => Ok(()),
      _ => {
        self.formatted.push_str(token.text());
        Ok(())
      }
    }
  }

  /// Apply one newline token, including dangling-newline recovery.
  fn newline(&mut self, token: &SyntaxToken) -> Result<(), CursorError> {
    let mut newline_count = token.text().newline_count();
    if let Some(dangling_count) = dangling_newlines(token)? {
      self.dangling_newlines = self.dangling_newlines.saturating_add(dangling_count);
      return Ok(());
    }
    newline_count = newline_count.saturating_add(self.dangling_newlines);
    self.dangling_newlines = 0;

    if newline_count > 1 {
      flush_comments(&mut self.comments, &mut self.formatted, &self.context, &self.scoped_options);
      flush_entries(&mut self.entries, &mut self.formatted, &self.scoped_options, &self.context)?;
      self.skipped_newlines = 0;
    }
    self.formatted.extend(
      self
        .scoped_options
        .newlines(newline_count.saturating_sub(self.skipped_newlines)),
    );
    Ok(())
  }

  /// Defer one comment after flushing any entry group that precedes it.
  fn comment(&mut self, token: &SyntaxToken) -> Result<(), CursorError> {
    self.flush_entry_boundary()?;
    self.comments.push(token.text().to_owned());
    self.skipped_newlines = self.skipped_newlines.saturating_add(1);
    Ok(())
  }
}

/// Determine the indentation level using the indentation history.
///
/// The latest key that is a strict prefix is used and indented. If none is found, the default
/// indentation is used.
#[allow(
  clippy::single_call_fn,
  reason = "the named policy isolates prefix-history lookup from root rendering and keeps fallback indentation explicit"
)]
fn table_indent_level(history: &[(Keys, usize)], current_key: &Keys, default_indent: usize) -> usize {
  history
    .iter()
    .rev()
    .find_map(|history_entry| {
      (current_key.contains(&history_entry.0) && current_key != &history_entry.0).then_some(history_entry.1.saturating_add(1))
    })
    .unwrap_or(default_indent)
}

/// Reformat one entry value when any rendered line exceeds the configured width.
#[allow(
  clippy::single_call_fn,
  reason = "the helper owns the width calculation and multiline re-rendering decision for one deferred entry"
)]
fn expand_overwidth_entry(
  entry: &mut FormattedEntry,
  indent_chars_count: usize,
  options: &Options,
  context: &Context,
) -> Result<(), CursorError> {
  let comment_chars_count = entry
    .comment
    .as_ref()
    .map_or(0, |comment| comment.chars().count().saturating_add(1));
  let line_count = entry.value.split('\n').count();

  for (line_index, line) in entry.value.split('\n').enumerate() {
    let mut chars_count = line.chars().count();
    if line_index == 0 {
      chars_count = chars_count.saturating_add(indent_chars_count);
      chars_count = chars_count.saturating_add(entry.key.chars().count());
      chars_count = chars_count.saturating_add(if options.compact_entries { 1 } else { 3 });
    }
    if line_index.saturating_add(1) == line_count {
      chars_count = chars_count.saturating_add(comment_chars_count);
    }
    if chars_count <= options.column_width {
      continue;
    }

    let mut multiline_context = context.clone();
    multiline_context.force_multiline = true;
    let Some(value_syntax) = entry.value_syntax.as_ref() else {
      return Ok(());
    };
    let formatted_value = format_value(value_syntax, options, &multiline_context)?;
    entry.value.clear();
    if let Some(trailing_comment) = formatted_value.trailing_comment() {
      entry.comment = Some(trailing_comment);
    }
    formatted_value.append_to(&mut entry.value);
    return Ok(());
  }
  Ok(())
}

/// Flush deferred entries into the formatted string.
fn flush_entries(
  entry_group: &mut Vec<FormattedEntry>,
  formatted: &mut String,
  options: &Options,
  context: &Context,
) -> Result<(), CursorError> {
  if options.reorder_keys {
    entry_group.sort();
  }

  let indent_chars_count = context.indent_level.saturating_mul(options.indent_string.chars().count());

  // We check for too long lines, and try to expand them if possible.
  // We don't take vertical alignment into account for simplicity.
  if options.array_auto_expand {
    for entry in entry_group.iter_mut() {
      expand_overwidth_entry(entry, indent_chars_count, options, context)?;
    }
  }

  let mut comment_count: usize = 0;
  // Transform the entries into generic rows that can be aligned.
  let rows = take(entry_group)
    .into_iter()
    .map(|entry| {
      let mut row = Vec::with_capacity(5);

      row.push(context.indent(options).collect::<String>());
      row.push(entry.key);
      row.push("=".to_owned());
      row.push(entry.value);
      if let Some(comment) = entry.comment {
        row.push(comment);
        comment_count = comment_count.saturating_add(1);
      }

      row
    })
    .collect::<Vec<_>>();

  let align_comments = options.should_align_comments(comment_count);
  *formatted += &format_rows(
    if !options.align_entries && !align_comments {
      0..0
    } else if !options.align_entries && align_comments {
      3..usize::MAX
    } else if options.align_entries && !align_comments {
      0..3
    } else {
      0..usize::MAX
    },
    if options.compact_entries {
      3..usize::MAX
    } else {
      1..usize::MAX
    },
    &rows,
    options.newline(),
    " ",
  );
  Ok(())
}

/// Format one entry into deferred key, value, and comment columns.
fn format_entry(node: &SyntaxNode, options: &Options, context: &Context) -> Result<FormattedEntry, CursorError> {
  let mut key = String::new();
  let mut rendered_value = String::new();
  let mut comment = None;
  let mut value_syntax = None;

  for step in node.try_children_with_tokens() {
    match step? {
      NodeOrToken::Node(child_node) => match child_node.kind() {
        KEY => {
          format_key(&child_node, &mut key, options, context)?;
        }
        VALUE => {
          value_syntax = Some(child_node.clone());
          let formatted_value = format_value(&child_node, options, context)?;
          if let Some(trailing_comment) = formatted_value.trailing_comment() {
            comment = Some(trailing_comment);
          }
          formatted_value.append_to(&mut rendered_value);
        }
        _ => rendered_value.push_str(&child_node.to_string()),
      },
      NodeOrToken::Token(token) => {
        if token.kind() == COMMENT {
          comment = Some(token.text().into());
        }
      }
    }
  }

  let cleaned_key = key.replace(['\'', '"'], "").split('.').map(ToOwned::to_owned).collect();

  Ok(FormattedEntry {
    value_syntax,
    key,
    cleaned_key,
    value: rendered_value,
    comment,
  })
}

/// Append a key without whitespace around its identifiers and periods.
fn format_key(node: &SyntaxNode, formatted: &mut String, _options: &Options, _context: &Context) -> Result<(), CursorError> {
  // Idents and periods without whitespace
  for step in node.try_children_with_tokens() {
    match step? {
      NodeOrToken::Node(_) => {}
      NodeOrToken::Token(token) => match token.kind() {
        WHITESPACE | NEWLINE => {}
        _ => {
          *formatted += token.text();
        }
      },
    }
  }
  Ok(())
}

/// Format one value and return any trailing comment to its owning entry or array item.
fn format_value(node: &SyntaxNode, options: &Options, context: &Context) -> Result<FormattedValue, CursorError> {
  let mut rendered_value = String::new();
  let mut comment = None;

  let mut scoped_options = options.clone();
  context.update_options(&mut scoped_options, node.text_range());

  for step in node.try_children_with_tokens() {
    match step? {
      NodeOrToken::Node(child_node) => match child_node.kind() {
        ARRAY => {
          let formatted = ArrayFormatter::new(&child_node, &scoped_options, context)?.format(&child_node)?;
          if let Some(trailing_comment) = formatted.trailing_comment() {
            comment = Some(trailing_comment);
          }
          formatted.append_to(&mut rendered_value);
        }
        INLINE_TABLE => {
          let formatted = format_inline_table(&child_node, &scoped_options, context)?;
          if let Some(trailing_comment) = formatted.trailing_comment() {
            comment = Some(trailing_comment);
          }
          formatted.append_to(&mut rendered_value);
        }
        _ => rendered_value.push_str(&child_node.to_string()),
      },
      NodeOrToken::Token(token) => match token.kind() {
        NEWLINE | WHITESPACE => {}
        COMMENT => {
          comment = Some(token.text().into());
        }
        _ => {
          rendered_value = token.text().into();
        }
      },
    }
  }

  Ok(FormattedValue::new(rendered_value, comment))
}

/// Format one inline table without transferring its trailing comment into the value text.
#[allow(
  clippy::single_call_fn,
  reason = "the named phase owns inline-table spacing, deterministic child ordering, and trailing-comment separation"
)]
fn format_inline_table(node: &SyntaxNode, options: &Options, context: &Context) -> Result<FormattedValue, CursorError> {
  let mut formatted = String::new();
  let mut comment = None;

  let mut inline_context = context.clone();
  if inline_context.force_multiline {
    inline_context.force_multiline = options.inline_table_expand;
  }

  let children = node.try_children().collect::<Result<Vec<_>, CursorError>>()?;
  let child_count = children.len();

  if child_count == 0 {
    formatted = "{}".into();
  }

  let mut sorted_children = options.reorder_inline_tables.then(|| {
    children
      .into_iter()
      .sorted_unstable_by(|x, y| x.to_string().cmp(&y.to_string()))
      .collect::<VecDeque<_>>()
  });

  let mut node_index: usize = 0;
  for step in node.try_children_with_tokens() {
    match step? {
      NodeOrToken::Node(child_node) => {
        if node_index != 0 {
          formatted += ", ";
        }

        let child = if options.reorder_inline_tables {
          sorted_children.as_mut().and_then(VecDeque::pop_front).unwrap_or(child_node)
        } else {
          child_node
        };

        let entry = format_entry(&child, options, &inline_context)?;
        entry.append_to(&mut formatted, options);

        node_index = node_index.saturating_add(1);
      }
      NodeOrToken::Token(token) => match token.kind() {
        BRACE_START => {
          if child_count == 0 {
            // We're only interested in trailing comments.
            continue;
          }

          formatted += "{";
          if !options.compact_inline_tables {
            formatted += " ";
          }
        }
        BRACE_END => {
          if child_count == 0 {
            // We're only interested in trailing comments.
            continue;
          }

          if !options.compact_inline_tables {
            formatted += " ";
          }
          formatted += "}";
        }
        WHITESPACE | COMMA => {}
        COMMENT => {
          comment = Some(token.text().into());
        }
        _ => formatted += token.text(),
      },
    }
  }

  Ok(FormattedValue::new(formatted, comment))
}
/// Return whether the source-backed array currently spans multiple lines.
#[allow(
  clippy::single_call_fn,
  reason = "the predicate names the source-shape input to array expansion and collapse policy"
)]
fn is_array_multiline(node: &SyntaxNode) -> Result<bool, CursorError> {
  process_results(node.try_descendants_with_tokens(), |mut elements| {
    elements.any(|n| n.kind() == NEWLINE)
  })
}

/// Return whether an array has no comments that would be displaced by collapsing it.
#[allow(
  clippy::single_call_fn,
  reason = "the predicate makes comment preservation an explicit guard on automatic array collapse"
)]
fn can_collapse_array(node: &SyntaxNode) -> Result<bool, CursorError> {
  process_results(node.try_descendants_with_tokens(), |mut elements| {
    !elements.any(|n| n.kind() == COMMENT)
  })
}

/// Flush deferred array values using the active single-line or multiline layout.
#[allow(
  clippy::single_call_fn,
  reason = "the named helper owns reordering, comma attachment, and row layout apart from array traversal state"
)]
fn flush_array_values(
  value_group: &mut Vec<(String, Option<String>)>,
  comma_group: &mut Vec<bool>,
  formatted: &mut String,
  context: &Context,
  options: &Options,
  multiline: bool,
) {
  if options.reorder_arrays {
    value_group.sort_unstable_by(|left, right| left.0.cmp(&right.0));
  }

  for (has_comma, value_pair) in take(comma_group).into_iter().zip(value_group.iter_mut()) {
    if has_comma {
      value_pair.0 += ",";
    }
  }

  if !multiline {
    for (index, (rendered_value, comment)) in take(value_group).into_iter().enumerate() {
      if index != 0 {
        *formatted += " ";
      }
      *formatted += &rendered_value;
      if let Some(trailing_comment) = comment {
        *formatted += " ";
        *formatted += &trailing_comment;
      }
    }
    return;
  }

  let mut comment_count: usize = 0;
  let rows = take(value_group)
    .into_iter()
    .map(|(rendered_value, comment)| {
      let mut row = Vec::with_capacity(5);
      row.push(context.indent(options).collect::<String>());
      row.push(rendered_value);
      if let Some(trailing_comment) = comment {
        row.push(trailing_comment);
        comment_count = comment_count.saturating_add(1);
      }
      row
    })
    .collect::<Vec<_>>();

  let align_comments = options.should_align_comments(comment_count);
  *formatted += &format_rows(
    if align_comments { 0..usize::MAX } else { 0..0 },
    1..usize::MAX,
    &rows,
    options.newline(),
    " ",
  );
}

/// Attach a same-line comment to the final deferred array value.
#[allow(
  clippy::single_call_fn,
  reason = "the helper isolates trailing-comment ownership from standalone array-comment rendering"
)]
fn attach_trailing_array_comment(value_group: &mut [(String, Option<String>)], comment: &str) {
  if let Some(last_value) = value_group.last_mut() {
    last_value.1 = Some(comment.to_owned());
  }
}

/// Stateful owner of one array's layout, deferred values, and structural output.
#[derive(Debug)]
struct ArrayFormatter<'format> {
  /// Active array formatting options.
  options:                &'format Options,
  /// Context inherited by the array delimiters.
  context:                &'format Context,
  /// Context inherited by array values and standalone comments.
  inner_context:          Context,
  /// Whether the result uses a line per value.
  multiline:              bool,
  /// Rendered output accumulated so far.
  formatted:              String,
  /// Deferred rendered values and their same-line comments.
  values:                 Vec<(String, Option<String>)>,
  /// Deferred comma decisions corresponding one-to-one with `values`.
  commas:                 Vec<bool>,
  /// Source newlines accounted for by deferred values.
  skip_newlines:          usize,
  /// Newlines separated from their successor by whitespace.
  dangling_newline_count: usize,
  /// Number of value nodes already consumed.
  child_index:            usize,
  /// Number of child nodes in the source array.
  child_count:            usize,
}

impl<'format> ArrayFormatter<'format> {
  /// Construct formatting state and decide the array's final layout mode.
  #[allow(
    clippy::single_call_fn,
    reason = "the named constructor owns the collapse-versus-expand layout decision before any element is consumed"
  )]
  fn new(node: &SyntaxNode, options: &'format Options, context: &'format Context) -> Result<Self, CursorError> {
    let source_multiline = is_array_multiline(node)? || context.force_multiline;
    let multiline = if can_collapse_array(node)? && options.array_auto_collapse && !context.force_multiline {
      false
    } else {
      source_multiline
    };
    let mut inner_context = context.clone();
    if multiline {
      inner_context.indent_level = inner_context.indent_level.saturating_add(1);
    }

    Ok(Self {
      options,
      context,
      inner_context,
      multiline,
      formatted: String::new(),
      values: Vec::new(),
      commas: Vec::new(),
      skip_newlines: 0,
      dangling_newline_count: 0,
      child_index: 0,
      child_count: process_results(node.try_children(), |children| children.count())?,
    })
  }

  /// Consume every syntax element and return the complete rendered value.
  fn format(mut self, node: &SyntaxNode) -> Result<FormattedValue, CursorError> {
    for step in node.try_children_with_tokens() {
      match step? {
        NodeOrToken::Node(child_node) if child_node.kind() == VALUE => self.value(&child_node)?,
        NodeOrToken::Node(child_node) => self.structural_node(&child_node),
        NodeOrToken::Token(token) => self.token(&token)?,
      }
    }
    Ok(self.finish())
  }

  /// Defer one formatted array value and its eventual comma.
  fn value(&mut self, child_node: &SyntaxNode) -> Result<(), CursorError> {
    if self.multiline && self.formatted.ends_with('[') {
      self.formatted += self.options.newline();
    }

    let formatted_value = format_value(child_node, self.options, &self.inner_context)?;
    let mut rendered_value = String::new();
    formatted_value.append_to(&mut rendered_value);
    let has_comma = self.child_index.saturating_add(1) < self.child_count || (self.multiline && self.options.array_trailing_comma);
    self.commas.push(has_comma);
    self.values.push((rendered_value, formatted_value.trailing_comment()));
    self.skip_newlines = self.skip_newlines.saturating_add(1);
    self.child_index = self.child_index.saturating_add(1);
    Ok(())
  }

  /// Preserve an unexpected structural child after committing deferred values.
  fn structural_node(&mut self, child_node: &SyntaxNode) {
    self.flush();
    self.formatted.push_str(&child_node.to_string());
  }

  /// Dispatch one array punctuation or trivia token.
  fn token(&mut self, token: &SyntaxToken) -> Result<(), CursorError> {
    match token.kind() {
      BRACKET_START => {
        self.opening_bracket();
        Ok(())
      }
      BRACKET_END => {
        self.closing_bracket();
        Ok(())
      }
      NEWLINE => self.newline(token),
      COMMENT => self.comment(token),
      _ => Ok(()),
    }
  }

  /// Render the opening bracket and optional compact-mode padding.
  fn opening_bracket(&mut self) {
    self.formatted.push('[');
    if !self.options.compact_arrays && !self.multiline {
      self.formatted.push(' ');
    }
  }

  /// Commit deferred values and render the closing bracket at its outer indentation.
  fn closing_bracket(&mut self) {
    self.flush();
    if self.multiline && !self.formatted.ends_with('\n') {
      self.formatted += self.options.newline();
    }
    if self.multiline {
      self.formatted.extend(self.context.indent(self.options));
    }
    if !self.multiline && !self.options.compact_arrays {
      self.formatted.push(' ');
    }
    self.formatted.push(']');
  }

  /// Reconcile one source newline token with deferred values and blank-line policy.
  fn newline(&mut self, token: &SyntaxToken) -> Result<(), CursorError> {
    if !self.multiline {
      return Ok(());
    }

    let mut newline_count = token.text().newline_count();
    if let Some(dangling_count) = dangling_newlines(token)? {
      self.dangling_newline_count = self.dangling_newline_count.saturating_add(dangling_count);
      return Ok(());
    }
    newline_count = newline_count.saturating_add(self.dangling_newline_count);
    self.dangling_newline_count = 0;

    if newline_count > 1 {
      self.flush();
      self.skip_newlines = 0;
    }
    self
      .formatted
      .extend(self.options.newlines(newline_count.saturating_sub(self.skip_newlines)));
    Ok(())
  }

  /// Attach a same-line comment or render one standalone array comment.
  fn comment(&mut self, token: &SyntaxToken) -> Result<(), CursorError> {
    let newline_before = process_results(token.try_siblings_with_tokens(rowan::Direction::Prev), |siblings| {
      siblings
        .skip(1)
        .find(|sibling| sibling.kind() != WHITESPACE)
        .is_some_and(|sibling| sibling.kind() == NEWLINE)
    })?;

    if !newline_before && !self.values.is_empty() {
      attach_trailing_array_comment(&mut self.values, token.text());
      return Ok(());
    }

    let had_values = !self.values.is_empty();
    self.flush();
    if had_values {
      self.formatted += self.options.newline();
      self.skip_newlines = 0;
    }

    if self.formatted.ends_with('[') {
      self.formatted.push(' ');
    } else {
      self.formatted.extend(self.inner_context.indent(self.options));
    }
    self.formatted += token.text();
    Ok(())
  }

  /// Commit every deferred value using the selected array layout.
  fn flush(&mut self) {
    flush_array_values(
      &mut self.values, &mut self.commas, &mut self.formatted, &self.inner_context, self.options, self.multiline,
    );
  }

  /// Normalize a syntax-less empty array and publish the rendered value.
  fn finish(mut self) -> FormattedValue {
    if self.formatted.is_empty() {
      self.formatted = "[]".into();
    }
    FormattedValue::new(self.formatted, None)
  }
}

/// Format one table header while returning its trailing comment separately.
#[allow(
  clippy::single_call_fn,
  reason = "the named phase isolates table-header key rendering from document-level comment alignment"
)]
fn format_table_header(node: &SyntaxNode, options: &Options, context: &Context) -> Result<FormattedValue, CursorError> {
  let mut formatted = String::new();
  let mut comment = None;

  for step in node.try_children_with_tokens() {
    match step? {
      NodeOrToken::Node(child_node) => {
        format_key(&child_node, &mut formatted, options, context)?;
      }
      NodeOrToken::Token(token) => match token.kind() {
        WHITESPACE | NEWLINE => {}
        COMMENT => {
          comment = Some(token.text().to_owned());
        }
        _ => formatted += token.text(),
      },
    }
  }

  Ok(FormattedValue::new(formatted, comment))
}

/// Count logical line-feed characters in formatted source.
trait NewlineCount {
  /// Return the number of logical line-feed characters.
  fn newline_count(&self) -> usize;
}

impl NewlineCount for &str {
  fn newline_count(&self) -> usize {
    self.chars().filter(|character| character == &'\n').count()
  }
}

/// Align selected row columns and join the rows with the configured separators.
fn format_rows<R, S>(align_range: Range<usize>, separator_range: Range<usize>, rows: &[R], newline: &str, separator: &str) -> String
where
  R: AsRef<[S]>,
  S: AsRef<str>,
{
  let mut out = String::new();

  // We currently don't support vertical alignment of complex data.
  let can_align = rows
    .iter()
    .flat_map(|row| row.as_ref().iter())
    .all(|column| !column.as_ref().contains('\n'));

  let diff_widths = |range: Range<usize>, target_row: &R| -> usize {
    let mut max_width = 0_usize;

    for candidate_row in rows {
      let row_len = candidate_row.as_ref().len();

      let row_range = cmp::min(range.start, row_len.saturating_sub(1))..cmp::min(range.end, row_len);

      let width = candidate_row
        .as_ref()
        .get(row_range)
        .unwrap_or(&[])
        .iter()
        .map(|column| column.as_ref().chars().count())
        .fold(0, usize::saturating_add);
      max_width = cmp::max(max_width, width);
    }

    let row_width = target_row
      .as_ref()
      .get(range)
      .unwrap_or(&[])
      .iter()
      .map(|column| column.as_ref().chars().count())
      .fold(0, usize::saturating_add);

    max_width.saturating_sub(row_width)
  };

  for (row_idx, row) in rows.iter().enumerate() {
    if row_idx != 0 {
      out += newline;
    }

    let mut last_align_idx = 0_usize;

    for (column_index, column) in row.as_ref().iter().enumerate() {
      if column_index > separator_range.start && column_index <= separator_range.end.saturating_add(1) && column_index < row.as_ref().len()
      {
        out += separator;
      }

      out += column.as_ref();

      if can_align
        && align_range.start <= column_index
        && align_range.end > column_index
        && column_index.saturating_add(1) < row.as_ref().len()
      {
        let next_column_index = column_index.saturating_add(1);
        let diff = diff_widths(last_align_idx..next_column_index, row);
        out.extend(repeat_n(" ", diff));
        last_align_idx = next_column_index;
      }
    }
  }

  out
}

/// Special handling of blank lines.
///
/// A design decision was made in the parser that newline (LF) characters
/// and whitespace (" ", and \t) are part of separate tokens.
///
/// Generally we count the amount of blank lines by counting LF characters in a token,
/// however if any of the consecutive blank lines contain empty characters,
/// this way of counting becomes unreliable.
///
/// So we check if the newlines are followed by whitespace,
/// then newlines again, and return the count here,
/// and we can add these values up.
fn dangling_newlines(token: &SyntaxToken) -> Result<Option<usize>, CursorError> {
  let newline_count = token.text().newline_count();

  let Some(next) = token
    .try_next_sibling_or_token()?
    .filter(|sibling| sibling.kind() == WHITESPACE)
  else {
    return Ok(None);
  };
  let after_whitespace = next.try_next_sibling_or_token()?;
  Ok(
    after_whitespace
      .filter(|sibling| sibling.kind() == NEWLINE)
      .map(|_| newline_count),
  )
}

#[cfg(test)]
mod tests {
  //! Behavioral fixtures for source-preserving TOML formatting.

  use std::fmt::Debug;
  use std::iter::once;

  use strict_test_support::PredicateFailure;
  use strict_test_support::ensure_that;

  #[cfg(feature = "serde")]
  use crate::dom::Node;
  use crate::formatter;
  use crate::formatter::FormatError;
  use crate::formatter::OptionParseError;
  use crate::formatter::Options;
  use crate::formatter::OptionsIncomplete;
  use crate::formatter::ScopedOptions;
  use crate::parser::parse;
  use crate::test_support::parse_with_dom;

  /// Expected text and the complete native formatting result.
  type FormattedObservation = (String, Result<String, FormatError>);

  /// Compare a formatter result while retaining its exact behavioral expectation.
  fn ensure_formatted(
    expected: &str,
    actual: Result<String, FormatError>,
  ) -> Result<FormattedObservation, PredicateFailure<FormattedObservation>> {
    ensure_that(
      (expected.to_owned(), actual),
      "formatted TOML must match the exact expected source",
      |observed| observed.1.as_ref().is_ok_and(|formatted| formatted == &observed.0),
    )
  }

  /// Format one source fixture and retain its complete comparison outcome.
  fn ensure_source_format(
    source: &str,
    expected: &str,
    options: &Options,
  ) -> Result<FormattedObservation, PredicateFailure<FormattedObservation>> {
    ensure_formatted(expected, formatter::format(source, options))
  }

  /// One exact formatter behavior case with a policy-specific failure context.
  #[derive(Debug)]
  struct FormatCase<'source> {
    /// Unformatted source.
    source:   &'source str,
    /// Exact formatted source.
    expected: &'source str,
    /// Formatting policy under test.
    options:  Options,
    /// Behavior named by this case.
    context:  &'static str,
  }

  /// Source, expectation, policy, context, and complete native result for a formatter case.
  type FormatObservation = (String, String, Options, &'static str, Result<String, FormatError>);

  /// Exercise exact formatter cases without discarding earlier cases or policy context.
  fn ensure_format_cases<const CASES: usize>(
    cases: [FormatCase<'_>; CASES],
  ) -> Result<[FormatObservation; CASES], PredicateFailure<[FormatObservation; CASES]>> {
    let observed = cases.map(|case| {
      let actual = formatter::format(case.source, &case.options);
      (case.source.to_owned(), case.expected.to_owned(), case.options, case.context, actual)
    });
    ensure_that(
      observed,
      "every formatter policy case must retain its exact expected source",
      |values| {
        values
          .iter()
          .all(|value| value.4.as_ref().is_ok_and(|actual| actual == &value.1))
      },
    )
  }

  /// Build input and expected documents from one line-level formatting map.
  fn paired_line_documents(lines: &[(&str, &str)]) -> (String, String) {
    let source = lines.iter().map(|line| line.0).collect::<Vec<_>>().join("\n");
    let expected = lines.iter().map(|line| line.1).collect::<Vec<_>>().join("\n");
    (source, expected)
  }

  /// Build one consistently indented four-level nested-array document.
  fn nested_array_document(values: &[&str]) -> String {
    let elements = values
      .iter()
      .map(|value| format!("    [\n        [\n            [\n                {value},\n            ],\n        ],\n    ],\n"))
      .collect::<Vec<_>>()
      .concat();
    format!("\nmy_array = [\n{elements}]\n")
  }

  /// Build one four-level nested array with a configurable value suffix and blank-line run.
  fn nested_single_value_array(value_suffix: &str, blank_lines: usize) -> String {
    let line_breaks = "\n".repeat(blank_lines.saturating_add(1));
    format!(
    "\nmy_array = [\n    [\n        [\n            [\n                \"my_value\"{value_suffix}{line_breaks}            ]\n        ]\n    ]\n]\n"
  )
  }

  /// Formatting policy shared by depth-preserving nested-array fixtures.
  fn nested_array_policy() -> Options {
    Options {
      array_auto_collapse: false,
      array_trailing_comma: false,
      indent_string: "    ".into(),
      ..Default::default()
    }
  }

  /// Shared source for enabled/disabled single-comment alignment polarity.
  fn single_comment_alignment_source() -> &'static str {
    r#"
entry1 = "string"  # trailing comment
entry2 = "longer_string"

my_array = [
  #Items
  "abc",
  "b", # Some comment
  "caa",
 # comment
  # Other stuff
]
"#
  }

  /// Keep every syntax-backed public formatter entry point aligned.
  #[test]
  fn public_entry_points_preserve_syntax_contracts() -> Result<(), impl Debug> {
    let options = Options {
      reorder_keys: true,
      trailing_newline: false,
      ..Options::default()
    };
    let roots = parse("b=2\na=1\n").map(|parsed| {
      let green = formatter::format_green(parsed.green().clone(), &options);
      let rooted = parsed.clone().into_syntax().map(|syntax| {
        let formatted = formatter::format_syntax(&syntax, &options);
        let entry = syntax
          .try_first_child()
          .map(|first| first.map(|child| (formatter::format_syntax(&child, &options), child)));
        (formatted, entry)
      });
      (parsed, green, rooted)
    });
    let scoped = parse("value    =1\n").map(|parsed| {
      let formatted = parsed.clone().into_syntax().and_then(|syntax| {
        let full_range = syntax.text_range();
        parsed
          .clone()
          .into_dom()
          .map(|dom| formatter::format_with_scopes(&dom, &Options::default(), &[full_range], ScopedOptions::default()))
      });
      (parsed, formatted)
    });
    ensure_that(
      (roots, scoped),
      "public formatter entry points must preserve root policy, non-root source, and error ranges",
      |observed| {
        observed.0.as_ref().is_ok_and(|root| {
          root.1 == Ok("a = 1\nb = 2".to_owned())
            && root
              .2
              .as_ref()
              .is_ok_and(|rooted| rooted.0 == root.1 && matches!(rooted.1, Ok(Some(ref entry)) if entry.0 == Ok(entry.1.to_string())))
        }) && observed.1.as_ref().is_ok_and(|scope| {
          scope
            .1
            .as_ref()
            .is_ok_and(|formatted| formatted.as_ref().is_ok_and(|text| text == "value    =1\n"))
        })
      },
    )
    .map(drop)
    .map_err(Box::new)
  }

  /// Format detached semantic values through the public scoped formatter.
  #[cfg(feature = "serde")]
  #[test]
  fn detached_public_entry_point_uses_the_typed_renderer() -> Result<(), impl Debug> {
    let options = Options {
      trailing_newline: false,
      ..Options::default()
    };
    let observed = serde_json::from_value::<Node>(serde_json::json!({ "value": 1 })).map(|detached| {
      let formatted = formatter::format_with_scopes(&detached, &options, &[], ScopedOptions::default());
      (detached, formatted)
    });
    ensure_that(
      observed,
      "detached formatting must use the typed renderer and obey trailing-newline policy",
      |result| {
        result
          .as_ref()
          .is_ok_and(|value| value.1.as_ref().is_ok_and(|formatted| formatted == "value = 1"))
      },
    )
    .map(drop)
    .map_err(Box::new)
  }

  /// Keep compact-array padding and inline-table comments controlled by their declared policies.
  #[test]
  fn container_formatting_preserves_padding_and_comment_polarities() -> Result<(), impl Debug> {
    let padded = formatter::format("value=[1]\n", &Options {
      array_auto_collapse: false,
      array_auto_expand: false,
      compact_arrays: false,
      ..Options::default()
    });
    let commented = formatter::format("value = {\n  # retained\n  old = 1,\n}\n", &Options::default());
    ensure_that(
      (padded, commented),
      "non-compact arrays must receive symmetric padding and inline-table comments must remain",
      |observed| {
        observed.0.as_ref().is_ok_and(|value| value == "value = [ 1 ]\n")
          && observed.1.as_ref().is_ok_and(|value| value.contains("# retained"))
      },
    )
    .map(drop)
    .map_err(Box::new)
  }

  /// Parse Boolean, numeric, and textual formatter options through the generated option owner.
  #[test]
  fn textual_options_parse_each_declared_value_type() -> Result<(), impl Debug> {
    let mut options = Options::default();
    let update = options.update_from_str([("align_entries", "true"), ("column_width", "120"), ("indent_string", "\t")].into_iter());
    ensure_that(
      (options, update),
      "Boolean, numeric, and string options must update their declared fields",
      |observed| observed.1.is_ok() && observed.0.align_entries && observed.0.column_width == 120 && observed.0.indent_string == "\t",
    )
    .map(drop)
    .map_err(Box::new)
  }

  /// Distinguish a typed option-value failure from an unknown formatter option name.
  #[test]
  fn textual_options_reject_invalid_values_and_unknown_names() -> Result<(), impl Debug> {
    let mut options = Options::default();
    let invalid = options.update_from_str(once(("align_entries", "not-a-bool")));
    let unknown = options.update_from_str(once(("not_an_option", "true")));
    ensure_that(
      (options, invalid, unknown),
      "option failures must retain invalid values, scalar reasons, and unknown names",
      |observed| {
        matches!(observed.1, Err(OptionParseError::InvalidValue { ref key, ref input, expected: "bool", ref reason })
      if key == "align_entries" && input == "not-a-bool" && !reason.is_empty())
          && observed.2 == Err(OptionParseError::InvalidOption(String::from("not_an_option")))
      },
    )
    .map(drop)
    .map_err(Box::new)
  }

  /// Expand only arrays whose retained value syntax exceeds the configured column width.
  #[test]
  fn retained_value_syntax_drives_only_overwidth_array_expansion() -> Result<(), impl Debug> {
    let options = Options {
      array_auto_collapse: false,
      array_auto_expand: true,
      column_width: 24,
      ..Options::default()
    };
    ensure_format_cases([
      FormatCase {
        source:   "long_key = [1, 2, 3, 4, 5]\n",
        expected: "long_key = [\n  1,\n  2,\n  3,\n  4,\n  5,\n]\n",
        options:  options.clone(),
        context:  "over-width arrays must expand",
      },
      FormatCase {
        source: "key = [1, 2]\n",
        expected: "key = [1, 2]\n",
        options,
        context: "short arrays must remain compact",
      },
    ])
    .map(drop)
    .map_err(Box::new)
  }

  /// Preserve a malformed value-less entry without consuming the following valid entry.
  #[test]
  fn malformed_entry_without_value_is_preserved_tolerantly() -> Result<(), impl Debug> {
    ensure_that(
      formatter::format("missing =\nnext = 1\n", &Options {
        column_width: 1,
        ..Options::default()
      }),
      "tolerant formatting must preserve missing-value source and its following valid entry",
      |observed| {
        observed
          .as_ref()
          .is_ok_and(|formatted| formatted.contains("missing =") && formatted.contains("next = 1"))
      },
    )
    .map(drop)
    .map_err(Box::new)
  }

  /// Normalize standalone comment indentation as table nesting changes.
  #[test]
  fn comment_indentation() -> Result<(), impl Debug> {
    let (source, mut expected) = paired_line_documents(&[
      ("# aaasd", "# aaasd"),
      ("", ""),
      ("[profile]", "[profile]"),
      ("", ""),
      ("# asd", "# asd"),
      ("   # asd", "# asd"),
      ("", ""),
      ("# bsd ", "# bsd "),
      (" # bsd", "# bsd"),
      ("asd = \"\"", "asd = \"\""),
      ("", ""),
      ("# csd", "  # csd"),
      ("    [profile.release]", "  [profile.release]"),
      ("", ""),
      ("    incremental  = true ", "  incremental = true"),
      ("    lol = 2 #yo", "  lol = 2            #yo"),
      (
        "    debug = 0          # Set this to 1 or 2 to get more useful backtraces in debugger.",
        "  debug = 0          # Set this to 1 or 2 to get more useful backtraces in debugger.",
      ),
      ("", ""),
      ("    # asd", "  # asd"),
    ]);
    expected.push('\n');
    ensure_source_format(&source, &expected, &Options {
      indent_tables: true,
      ..Default::default()
    })
    .map(drop)
    .map_err(Box::new)
  }

  /// Preserve the blank-line boundary following an entry with an inline comment.
  #[test]
  fn comment_after_entry() -> Result<(), impl Debug> {
    let expected = "incremental = true

debug = 0 # Set this to 1 or 2 to get more useful backtraces in debugger.
";

    let formatted = formatter::format(expected, &Options::default());

    ensure_formatted(expected, formatted).map(drop)
  }

  /// Keep comments attached to the table header or entry that follows them.
  #[test]
  fn comment_before_entry() -> Result<(), impl Debug> {
    let expected = "

# hello
[lib]
# bello
incremental = true
";

    let formatted = formatter::format(expected, &Options::default());

    ensure_formatted(expected, formatted).map(drop)
  }

  /// Align scalar and composite entries against one shared trailing-comment column.
  #[test]
  fn align_composite_entries() -> Result<(), impl Debug> {
    let src = r#"k1 = 1                                                      # 111
k2 = false                                                  # 222
k3 = "public"                                               # 333
k4 = ["/home/www", "/var/lib/www"] # 4444444444444444444444
k6 = {a="yes", table="yes"} # 4444444444444444444444
k5 = false                                                  # 555
"#;

    let formatted = formatter::format(src, &Options {
      align_entries: true,
      ..Default::default()
    });

    let expected = r#"k1 = 1                             # 111
k2 = false                         # 222
k3 = "public"                      # 333
k4 = ["/home/www", "/var/lib/www"] # 4444444444444444444444
k6 = { a = "yes", table = "yes" }  # 4444444444444444444444
k5 = false                         # 555
"#;

    ensure_formatted(expected, formatted).map(drop)
  }

  /// Remove whitespace-only lines and cap excessive blank separation between tables.
  #[test]
  fn test_space_in_line() -> Result<(), impl Debug> {
    let src = r#" 
[foo]
 
foo = "bar"
 
bar = "foo"
 

 

 

[bar]
foo = "bar"
"#;
    let formatted = formatter::format(src, &Options {
      align_entries: true,
      ..Default::default()
    });

    let expected = r#"
[foo]

foo = "bar"

bar = "foo"


[bar]
foo = "bar"
"#;

    ensure_formatted(expected, formatted).map(drop)
  }

  /// Preserve an explanatory array-item comment and the array's closing comment.
  #[test]
  fn test_comment_in_array() -> Result<(), impl Debug> {
    let expected = r#"
[features]
myfeature = [
  "feature1",
  # needed because blah blah blah reason that only makes sense when attached to feature2
  "feature2",
] # comment2
nextfeature = []
"#;
    let formatted = formatter::format(expected, &Options {
      align_entries: false,
      ..Default::default()
    });

    ensure_formatted(expected, formatted).map(drop)
  }

  /// Preserve grouped standalone, disabled-item, and inline comments within an array.
  #[test]
  fn test_comments_in_array() -> Result<(), impl Debug> {
    let expected = r#"
[main]
my_array = [
  #Items
  "a",
  "b", # Some comment
  "c", # This is special

  # Other items
  "d",
  "e",
  "f",

  # Some other items we decided not to include
  # "g",
  # "h",
  # "i",

  "item",
]
"#;

    let formatted = formatter::format(expected, &Options::default());

    ensure_formatted(expected, formatted).map(drop)
  }

  /// Align trailing comments separately within root entries and array elements.
  #[test]
  fn test_align_comments() -> Result<(), impl Debug> {
    let src = r#"
entry1 = "string"  # trailing comment
entry2 = "longer_string"  # trailing comment

my_array = [
  #Items
  "abc",  # comment
  "b", # Some comment
  "caa",    # This is special
 # comment
  # Other stuff
]
"#;

    let expected = r#"
entry1 = "string"        # trailing comment
entry2 = "longer_string" # trailing comment

my_array = [
  #Items
  "abc", # comment
  "b",   # Some comment
  "caa", # This is special
  # comment
  # Other stuff
]
"#;

    let formatted = formatter::format(src, &Options {
      align_comments: true,
      ..Default::default()
    });

    ensure_formatted(expected, formatted).map(drop)
  }

  /// Exercise entry and trailing-comment alignment as independent policies.
  #[test]
  fn entry_and_comment_alignment_policies_are_independent() -> Result<(), impl Debug> {
    ensure_format_cases([
      FormatCase {
        source:   "\nentry1asdasd = \"string\"     # trailing comment\nentry2asd = \"longer_string\" # trailing comment\na = \
                   \"longer_string_hm\"      # trailing comment\n",
        expected: "\nentry1asdasd = \"string\"     # trailing comment\nentry2asd = \"longer_string\" # trailing comment\na = \
                   \"longer_string_hm\"      # trailing comment\n",
        options:  Options {
          align_comments: true,
          align_entries: false,
          ..Default::default()
        },
        context:  "comment alignment must remain active when entry alignment is disabled",
      },
      FormatCase {
        source:
          "\nentry1asdasd =  \"string\"     # trailing comment\nentry2asd   = \"longer_string\"        # trailing comment\na         = \
           \"longer_string_hm\" # trailing comment\n",
        expected: "\nentry1asdasd = \"string\" # trailing comment\nentry2asd    = \"longer_string\" # trailing comment\na            = \
                   \"longer_string_hm\" # trailing comment\n",
        options:  Options {
          align_comments: false,
          align_entries: true,
          ..Default::default()
        },
        context:  "entry alignment must remain active when comment alignment is disabled",
      },
    ])
    .map(drop)
    .map_err(Box::new)
  }

  /// Insert the required trailing comma while preserving nested-array indentation.
  #[test]
  fn test_nested_arrays() -> Result<(), impl Debug> {
    let src = r#"
my_array = [
    [
        "my_value",
    ]
]
"#;

    let expected = r#"
my_array = [
    [
        "my_value",
    ],
]
"#;

    ensure_source_format(src, expected, &Options {
      align_comments: false,
      align_entries: true,
      array_auto_collapse: false,
      indent_string: "    ".into(),
      ..Default::default()
    })
    .map(drop)
    .map_err(Box::new)
  }

  /// Expand an array only after its formatted entry crosses the configured width boundary.
  #[test]
  fn test_too_long_array() -> Result<(), impl Debug> {
    let src = r#"
array_is_just_right = ["this_line_is_exactly_80_characters_long", "filler_data"]
"#;

    let expected = r#"
array_is_just_right = ["this_line_is_exactly_80_characters_long", "filler_data"]
"#;

    let formatted = formatter::format(src, &Options {
      array_auto_collapse: false,
      array_auto_expand: true,
      indent_string: "    ".into(),
      ..Default::default()
    });

    let ordinary = ensure_formatted(expected, formatted);

    let narrow_source = r#"
array_is_a_bit_too_long = ["this_line_is_exactly_80_characters_long", "filler_data"]
"#;

    let narrow_expected = r#"
array_is_a_bit_too_long = [
    "this_line_is_exactly_80_characters_long",
    "filler_data",
]
"#;

    let narrow_formatted = formatter::format(narrow_source, &Options {
      array_auto_collapse: false,
      array_auto_expand: true,
      column_width: 80,
      indent_string: "    ".into(),
      ..Default::default()
    });

    ensure_that(
      (ordinary, ensure_formatted(narrow_expected, narrow_formatted)),
      "width boundaries must preserve both ordinary and expanded array formatting",
      |observed| observed.0.is_ok() && observed.1.is_ok(),
    )
    .map(drop)
    .map_err(Box::new)
  }

  /// Keep a representative Cargo manifest byte-stable under its formatter configuration.
  #[test]
  fn test_cargo_toml() -> Result<(), impl Debug> {
    let src = r#"
[package]
authors = ["tamasfe"]
categories = ["parser-implementations", "parsing"]
description = "A TOML parser, analyzer and formatter library"
edition = "2018"
homepage = "https://taplo.tamasfe.dev"
keywords = ["toml", "parser", "formatter", "linter"]
license = "MIT"
name = "taplo"
readme = "../README.md"
repository = "https://github.com/tamasfe/taplo"
version = "0.5.4"

[lib]
crate-type = ["cdylib", "lib"]

[features]
serde = ["serde_crate", "serde_json"]
schema = ["once_cell", "schemars", "serde"]
rewrite = []

[dependencies]
glob = "0.3"
indexmap = "1.6.2"
logos = "0.12.0"
regex = "1.5.4"
rowan = "0.12.6"
semver = { version = "1.0.3", features = ["serde"] }
smallvec = "1.6.1"

chrono = { version = "0.4", optional = true }
time = { version = "0.2", optional = true }

once_cell = { version = "1.8.0", optional = true }
schemars = { version = "0.8.3", optional = true }
serde_crate = { package = "serde", version = "1", features = ["derive"], optional = true }
serde_json = { version = "1", optional = true }
verify = { version = "0.3", features = ["schemars", "serde"], optional = true }

[target.'cfg(target_arch = "wasm32")'.dependencies]
wasm-bindgen = { version = "0.2", features = ["serde-serialize"] }
toml = "0.7"

[dev-dependencies]
assert-json-diff = "2"
serde_json = "1"
toml = "0.7"
difference = "2.0.0"

[package.metadata.docs.rs]
features = ["serde", "schema", "chrono", "rewrite"]
"#;

    ensure_source_format(src, src, &Options {
      array_auto_collapse: false,
      array_auto_expand: true,
      column_width: 90,
      indent_string: "    ".into(),
      ..Default::default()
    })
    .map(drop)
    .map_err(Box::new)
  }

  /// Preserve deeply nested arrays, tables, and inline tables without flattening their layout.
  #[test]
  fn test_very_nested_arrays() -> Result<(), impl Debug> {
    let source = nested_array_document(&["\"my_value\"", "\"my_value\"", "[{ even = { more = [\"nested\"] } }]"]);

    ensure_source_format(&source, &source, &Options {
      array_auto_collapse: false,
      indent_string: "    ".into(),
      ..Default::default()
    })
    .map(drop)
    .map_err(Box::new)
  }

  /// Collapse a comment-free nested array hierarchy when compact collapsing is enabled.
  #[test]
  fn array_collapse() -> Result<(), impl Debug> {
    let source = nested_array_document(&["\"my_value\""]);

    let expected = r#"
my_array = [[[["my_value"]]]]
"#;

    ensure_source_format(&source, expected, &Options {
      array_auto_collapse: true,
      compact_arrays: true,
      indent_string: "    ".into(),
      ..Default::default()
    })
    .map(drop)
    .map_err(Box::new)
  }

  /// Append exactly one terminal newline when trailing newlines are enabled.
  #[test]
  fn trailing_newline() -> Result<(), impl Debug> {
    let src = "trailing_new_line = {}";

    let expected = "trailing_new_line = {}
";

    let formatted = formatter::format(src, &Options {
      array_auto_collapse: true,
      compact_arrays: true,
      indent_string: "    ".into(),
      ..Default::default()
    });

    ensure_formatted(expected, formatted).map(drop)
  }

  /// Remove the terminal newline when the formatter explicitly disables it.
  #[test]
  fn no_trailing_newline() -> Result<(), impl Debug> {
    let src = "no_new_line = {}
";

    let expected = "no_new_line = {}";

    ensure_source_format(src, expected, &Options {
      array_auto_collapse: true,
      compact_arrays: true,
      trailing_newline: false,
      indent_string: "    ".into(),
      ..Default::default()
    })
    .map(drop)
    .map_err(Box::new)
  }

  /// Compact assignment and inline-table separators while retaining aligned comments.
  #[test]
  fn test_compact_entries() -> Result<(), impl Debug> {
    let src = r#"
entry1asdasd =  "string"     # trailing comment
entry2asd   = "longer_string"        # trailing comment
a         = "longer_string_hm" # trailing comment
inline_table = { key = "value" }
"#;

    let expected = r#"
entry1asdasd="string"        # trailing comment
entry2asd="longer_string"    # trailing comment
a="longer_string_hm"         # trailing comment
inline_table={ key="value" }
"#;

    let formatted = formatter::format(src, &Options {
      align_comments: true,
      align_entries: false,
      compact_entries: true,
      ..Default::default()
    });

    ensure_formatted(expected, formatted).map(drop)
  }

  /// Apply line-ending and inline-container spacing policies independently.
  #[test]
  fn line_endings_and_inline_table_padding_follow_independent_policies() -> Result<(), impl Debug> {
    let line_endings = ensure_source_format("first=1\nsecond=2", "first = 1\r\nsecond = 2\r\n", &Options {
      crlf: true,
      ..Options::default()
    });
    let padding = ensure_source_format(
      "inline = { first = 1, second = 2 }\n",
      "inline = {first = 1, second = 2}\n",
      &Options {
        compact_inline_tables: true,
        ..Options::default()
      },
    );
    ensure_that(
      (line_endings, padding),
      "line endings and inline-table padding must follow independent policies",
      |observed| observed.0.is_ok() && observed.1.is_ok(),
    )
    .map(drop)
    .map_err(Box::new)
  }

  /// Omit trailing commas at every level of a nested array when that policy is disabled.
  #[test]
  fn array_no_trailing_comma() -> Result<(), impl Debug> {
    ensure_source_format(
      &nested_single_value_array(",", 0),
      &nested_single_value_array("", 0),
      &nested_array_policy(),
    )
    .map(drop)
  }

  /// Bound a long run of blank lines inside a nested array to the configured maximum.
  #[test]
  fn array_max_new_lines() -> Result<(), impl Debug> {
    ensure_source_format(
      &nested_single_value_array("", 11),
      &nested_single_value_array("", 2),
      &nested_array_policy(),
    )
    .map(drop)
  }

  /// Preserve entry and table indentation through nested tables and repeated table arrays.
  #[test]
  fn indent_entries() -> Result<(), impl Debug> {
    let src = r#"
[table]

  entry = "stuff"

  [table.subtable]
    nested_entry = 2

    [[table.subtable.array]]
      entry_array = [
        "value",
        [
          "nested_value"
        ]
      ]

    [[table.subtable.array]]
      entry_array = [
        "value",
        [
          "nested_value"
        ]
      ]

[not_sub_table]

  another_entry = 3
"#;

    let formatted = formatter::format(src, &Options {
      array_auto_collapse: false,
      array_trailing_comma: false,
      indent_entries: true,
      indent_tables: true,
      indent_string: "  ".into(),
      ..Default::default()
    });

    ensure_formatted(src, formatted).map(drop)
  }

  /// Preserve distinct comment groups around headers, entries, arrays, and end of input.
  #[test]
  fn multiple_comments() -> Result<(), impl Debug> {
    let src = r#"
# comments at the start
# comments at the start
# comments at the start

[table1] # comment after table

# comment before table
[table2] # comment after table
# comment under table

# multiple
# comment
# lines
entry = "value"

entry_2 = true # comment
# comment
# comment

# free-standing comments
# free-standing comments
# free-standing comments

# table comment
# table comment
[table3]
# comment after table
# comment after table
another_entry = 2

# free-standing comments
# free-standing comments
# free-standing comments

array = [ # comment at start
    "value",
    # multiple comments in array
    # multiple comments in array
    # multiple comments in array
    # multiple comments in array

    # multiple comments in array
    # multiple comments in array

    "value",

    # multiple comments in array
    # multiple comments in array
    "value",
] # trailing comment
# trailing comment under

# trailing comments
# trailing comments
# trailing comments
"#;

    let formatted = formatter::format(src, &Options {
      indent_string: "    ".into(),
      ..Default::default()
    });

    ensure_formatted(src, formatted).map(drop)
  }

  /// Indent entry-owned comments with their table while leaving root header comments unindented.
  #[test]
  fn multiple_comments_indented() -> Result<(), impl Debug> {
    let src = "
#General settings
[general]
    #Is Enabled?
    enabled = true
    #Cost
    #Range: > -2147483648
    cost = 10
    #Is Starter Glyph?
    starter = false
    #The maximum number of times this glyph may appear in a single spell
    #Range: > 1
    per_spell_limit = 2147483647

# table comments
# table comments
# table comments
[another_table]
    # comment under table
    # comment under table
";

    let formatted = formatter::format(src, &Options {
      indent_entries: true,
      indent_string: "    ".into(),
      ..Default::default()
    });

    ensure_formatted(src, formatted).map(drop)
  }

  /// Avoid inventing blank lines between adjacent sibling table sections.
  #[test]
  fn table_entries_no_blank_space() -> Result<(), impl Debug> {
    let src = r#"
[a]
hello = "world"
[b]
foo = ["bar"]
"#;

    let formatted = formatter::format(src, &Options {
      indent_string: "    ".into(),
      ..Default::default()
    });

    ensure_formatted(src, formatted).map(drop)
  }

  /// Keep adjacent sibling tables contiguous when their entries are indented.
  #[test]
  fn table_entries_no_blank_space_indent_entries() -> Result<(), impl Debug> {
    let src = r#"
[a]
    hello = "world"
[b]
    foo = ["bar"]
"#;

    let formatted = formatter::format(src, &Options {
      indent_entries: true,
      indent_string: "    ".into(),
      ..Default::default()
    });

    ensure_formatted(src, formatted).map(drop)
  }

  /// Keep nested table headers contiguous under combined table and entry indentation.
  #[test]
  fn table_entries_no_blank_space_indent_entries_and_tables() -> Result<(), impl Debug> {
    let src = r#"
[a]
    hello = "world"
    [a.b]
        foo = ["bar"]
"#;

    let formatted = formatter::format(src, &Options {
      indent_entries: true,
      indent_tables: true,
      indent_string: "    ".into(),
      ..Default::default()
    });

    ensure_formatted(src, formatted).map(drop)
  }

  /// Preserve a comment-only array body without manufacturing an element or comma.
  #[test]
  fn single_comment_in_array() -> Result<(), impl Debug> {
    let src = "
runtime-benchmarks = [
    # a comment
]
";

    let formatted = formatter::format(src, &Options {
      indent_entries: true,
      indent_tables: true,
      indent_string: "    ".into(),
      ..Default::default()
    });

    ensure_formatted(src, formatted).map(drop)
  }

  /// Derive stable indentation for nested tables across repeated array-of-table parents.
  #[test]
  fn table_indents() -> Result<(), impl Debug> {
    let src = r#"
[[table]]
    name = "Root Table 1"
    [table.nestedtable]
        name = "Nested parent"
        [[table.nestedtable.subtable]]
            name = "Subtable 1"
        [[table.nestedtable.subtable]]
            name = "Subtable 2"

[[table]]
    name = "Root Table 2"
"#;

    let formatted = formatter::format(src, &Options {
      indent_entries: true,
      indent_tables: true,
      indent_string: "    ".into(),
      ..Default::default()
    });

    ensure_formatted(src, formatted).map(drop)
  }

  /// Keep an over-width inline table on one line when expansion is disabled.
  #[test]
  fn no_expand_inline_table() -> Result<(), impl Debug> {
    let src = r#"
very_long_inline_table = { array = ["aaaaa", "aaaaa", "aaaaa", "aaaaa", "aaaaa", "aaaaa", "aaaaa", "aaaaa", "aaaaa"] }
"#;

    let formatted = formatter::format(src, &Options {
      indent_string: "  ".into(),
      inline_table_expand: false,
      ..Default::default()
    });

    ensure_formatted(src, formatted).map(drop)
  }

  /// Reorder inline-table keys recursively without disturbing surrounding document order.
  #[test]
  fn test_sorted_inline_tables() -> Result<(), impl Debug> {
    let src = "
foo = { b = 2, a = 1 }

bar = [
  { a = 1, b = 2, c = 3 },
  { b = 2, a = 1, d = 4, e = 5 },
]
";

    let expected = "
foo = { a = 1, b = 2 }

bar = [{ a = 1, b = 2, c = 3 }, { a = 1, b = 2, d = 4, e = 5 }]
";

    let formatted = formatter::format(src, &Options {
      reorder_inline_tables: true,
      ..Default::default()
    });

    ensure_formatted(expected, formatted).map(drop)
  }

  /// Sort values within blank-line-delimited array groups while preserving group boundaries.
  #[test]
  fn test_sorted_groupings_in_array() -> Result<(), impl Debug> {
    let src = r#"
foo = [
  "b",
  "a",
  "c",

  2021-01-01,
  1979-05-27,

  ["x", "a"],
  { b = 2, a = 1 },

  3,
  1,
  2,
  10, # due to the lexicographic order
  3
]
"#;

    let expected = r#"
foo = [
  "a",
  "b",
  "c",

  1979-05-27,
  2021-01-01,

  ["a", "x"],
  { b = 2, a = 1 },

  1,
  10, # due to the lexicographic order
  2,
  3,
  3,
]
"#;

    let formatted = formatter::format(src, &Options {
      reorder_arrays: true,
      ..Default::default()
    });

    ensure_formatted(expected, formatted).map(drop)
  }

  /// Exercise isolated trailing-comment alignment in both policy polarities.
  #[test]
  fn single_comment_alignment_obeys_both_policy_polarities() -> Result<(), impl Debug> {
    let (disabled_expected, enabled_expected) = paired_line_documents(&[
      ("", ""),
      (
        r#"entry1 = "string" # trailing comment"#,
        r#"entry1 = "string"        # trailing comment"#,
      ),
      (r#"entry2 = "longer_string""#, r#"entry2 = "longer_string""#),
      ("", ""),
      ("my_array = [", "my_array = ["),
      ("  #Items", "  #Items"),
      (r#"  "abc","#, r#"  "abc","#),
      (r#"  "b", # Some comment"#, r#"  "b",   # Some comment"#),
      (r#"  "caa","#, r#"  "caa","#),
      ("  # comment", "  # comment"),
      ("  # Other stuff", "  # Other stuff"),
      ("]", "]"),
      ("", ""),
    ]);

    ensure_format_cases([
      FormatCase {
        source:   single_comment_alignment_source(),
        expected: &disabled_expected,
        options:  Options {
          align_comments: true,
          align_single_comments: false,
          ..Default::default()
        },
        context:  "disabled single-comment alignment must leave isolated comments unpadded",
      },
      FormatCase {
        source:   single_comment_alignment_source(),
        expected: &enabled_expected,
        options:  Options {
          align_comments: true,
          align_single_comments: true,
          ..Default::default()
        },
        context:  "enabled single-comment alignment must pad isolated trailing comments",
      },
    ])
    .map(drop)
    .map_err(Box::new)
  }

  /// Treat brackets inside an array comment as comment text rather than delimiters.
  #[test]
  fn test_comment_with_brackets() -> Result<(), impl Debug> {
    let src = r#"
my_array = [
  # [x]
  "y",
]
"#;

    let expected = r#"
my_array = [
  # [x]
  "y",
]
"#;

    let formatted = formatter::format(src, &Options::default());

    ensure_formatted(expected, formatted).map(drop)
  }

  /// Retain an inline entry comment even when the configured column width is one.
  #[test]
  fn test_comment_after_entry() -> Result<(), impl Debug> {
    let src = r#"
a = "b" # comment
"#;

    let expected = r#"
a = "b" # comment
"#;
    let opt = Options {
      column_width: 1,
      ..Default::default()
    };
    let formatted = formatter::format(src, &opt);

    ensure_formatted(expected, formatted).map(drop)
  }

  /// Apply an array-reordering rule only to the exact path selected by its scope.
  #[test]
  fn test_entry_rule() -> Result<(), impl Debug> {
    let src = r#"
[foo]
sort_me = ["3", "2", "1"]
sort_me_not = ["3", "2", "1"]
"#;

    let expected = r#"
[foo]
sort_me = ["1", "2", "3"]
sort_me_not = ["3", "2", "1"]
"#;

    let observed = parse_with_dom(src, "the path-scope fixture must parse and publish its DOM").map(|(parsed, dom)| {
      let scopes = [("foo.sort_me", OptionsIncomplete {
        reorder_arrays: Some(true),
        ..Default::default()
      })];
      let formatted = formatter::format_with_path_scopes(&dom, &Options::default(), &[], scopes);
      (parsed, ensure_formatted(expected, formatted))
    });
    ensure_that(
      observed,
      "path-scoped array reordering must affect only the selected path",
      |result| result.as_ref().is_ok_and(|value| value.1.is_ok()),
    )
    .map(drop)
    .map_err(Box::new)
  }
}
