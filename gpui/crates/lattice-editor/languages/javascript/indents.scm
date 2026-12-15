; Where Enter indents in JavaScript: one level inside a bracket or a JSX
; element, and on the continuation line of a call, an assignment or a
; declaration. Zed's JavaScript query, at the revision gpui/Cargo.toml pins
; (GPL-3.0-or-later).

[
  (call_expression)
  (assignment_expression)
  (member_expression)
  (lexical_declaration)
  (variable_declaration)
  (assignment_expression)
  (if_statement)
  (for_statement)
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

(jsx_opening_element
  ">" @end) @indent

(jsx_element
  (jsx_opening_element) @start
  (jsx_closing_element)? @end) @indent
