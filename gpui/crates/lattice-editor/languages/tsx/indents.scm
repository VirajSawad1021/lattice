; Where Enter indents in TSX: TypeScript's places, and inside a JSX element.
; Zed's TSX query, at the revision gpui/Cargo.toml pins (GPL-3.0-or-later).

[
  (call_expression)
  (assignment_expression)
  (member_expression)
  (lexical_declaration)
  (variable_declaration)
  (assignment_expression)
] @indent

; Indent a braceless body (`if (x)\n  y()`). When the body is a `{}` block the
; `@end` stops the range before the brace so the block rule handles it instead,
; which keeps Allman-style braces unindented.
(if_statement
  consequence: (statement_block)? @end) @indent

(else_clause
  (statement_block)? @end) @indent

(for_statement
  body: (statement_block)? @end) @indent

(for_in_statement
  body: (statement_block)? @end) @indent

(while_statement
  body: (statement_block)? @end) @indent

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

(jsx_opening_element
  ">" @end) @indent

(jsx_element
  (jsx_opening_element) @start
  (jsx_closing_element)? @end) @indent
