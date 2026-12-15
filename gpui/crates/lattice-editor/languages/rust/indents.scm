; Where Enter indents in Rust: one level inside a bracket or a generic's
; angle brackets, and on the continuation line of a call, a field access, an
; assignment, a `let` or a `where` clause. Zed's Rust query, at the revision
; gpui/Cargo.toml pins (GPL-3.0-or-later).

[
  ((where_clause)
    _ @end)
  (field_expression)
  (call_expression)
  (assignment_expression)
  (let_declaration)
  (let_chain)
  (await_expression)
] @indent

(_
  "["
  "]" @end) @indent

(_
  "<"
  ">" @end) @indent

(_
  "{"
  "}" @end) @indent

(_
  "("
  ")" @end) @indent
