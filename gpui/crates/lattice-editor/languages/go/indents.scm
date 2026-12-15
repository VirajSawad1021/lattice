; Where Enter indents in Go: one level inside a bracket, and on the
; continuation line of a call, a selector or an assignment. Zed's Go query, at
; the revision gpui/Cargo.toml pins (GPL-3.0-or-later).

[
  (assignment_statement)
  (call_expression)
  (selector_expression)
] @indent

(_
  "["
  "]" @end) @indent

(_
  "{"
  "}" @end) @indent

(_
  "("
  ")" @end) @indent
