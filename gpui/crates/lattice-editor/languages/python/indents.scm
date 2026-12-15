; Where Enter indents in Python: one level inside an open bracket, and the
; blocks an `elif`, `else`, `except` or `finally` may follow (`@start.*`),
; which `config.toml`'s decrease_indent_patterns move those lines back to.
; Zed's Python query, at the revision gpui/Cargo.toml pins (GPL-3.0-or-later).

(_
  "["
  "]" @end) @indent

(_
  "{"
  "}" @end) @indent

(_
  "("
  ")" @end) @indent

(function_definition) @start.def

(class_definition) @start.class

(if_statement) @start.if

(for_statement) @start.for

(while_statement) @start.while

(with_statement) @start.with

(match_statement) @start.match

(try_statement) @start.try

(elif_clause) @start.elif

(else_clause) @start.else

(except_clause) @start.except

(finally_clause) @start.finally

(case_clause) @start.case
