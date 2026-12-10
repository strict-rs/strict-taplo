## Two independent error channels

Lexing and tree-construction failures (`ParseFailure`), recoverable syntax diagnostics (`Parse::diagnostics()`), and DOM diagnostics (`Node::validate()` / `Node::errors()`) are **separate**. A document can build a tree yet contain syntax diagnostics, can parse cleanly yet fail semantic validation, and can still produce a frozen DOM for editor recovery. Any code that requires valid TOML must consult all applicable channels.

Every step through a built tree can also fail with `rowan::CursorError`. Return it to the caller and keep it as the error source; never turn it into `None`, `false`, an empty list, or a default. Use `itertools::process_results` to run an ordinary iterator chain over a fallible Rowan iterator.
