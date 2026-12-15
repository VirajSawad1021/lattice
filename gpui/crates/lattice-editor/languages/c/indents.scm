; Where Enter indents in C: one level inside a bracket or a `case`, in a
; braceless `if`, `else`, `for`, `while` or `do` body and on a statement's
; continuation line, with the blocks a lone `{` or an `else` lines up with
; (`@start.*`, `config.toml`'s decrease_indent_patterns). Zed's C query, at
; the revision gpui/Cargo.toml pins (GPL-3.0-or-later).

[
  (field_expression)
  (assignment_expression)
  (init_declarator)
  (if_statement)
  (for_statement)
  (while_statement)
  (do_statement)
  (else_clause)
] @indent

(expression_statement
  (_) @indent
  ";" @end)

(_
  "{"
  "}" @end) @indent

(compound_statement
  (case_statement
    ":" @start)
  "}" @end) @indent

(compound_statement
  (case_statement)
  (case_statement) @outdent)

(_
  "("
  ")" @end) @indent

((comment) @indent
  (#match? @indent "^/\\*"))

(if_statement) @start.if

(for_statement) @start.for

(while_statement) @start.while

(do_statement) @start.do

(switch_statement) @start.switch

(else_clause) @start.else
