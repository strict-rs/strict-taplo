<!-- Do not edit; generated file. -->

# `taplo`

Parse, inspect, edit, and format TOML while retaining source positions, whitespace, and comments. The syntax tree preserves every character so tools can make localized edits to user-authored files.

Start with `taplo::parser::parse` and inspect its errors before editing. Use the syntax tree for token positions, the DOM for keys and values, and `dom::rewrite` for changes that preserve unrelated source text.
