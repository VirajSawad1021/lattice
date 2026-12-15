; Where Enter indents in a shell script: one level inside a bracket, with the
; blocks an `elif`, `else`, `fi`, `done` or `esac` may close (`@start.*`),
; which `config.toml`'s decrease_indent_patterns move those lines back to.
; Zed's shell script query, at the revision gpui/Cargo.toml pins
; (GPL-3.0-or-later).

(_
  "["
  "]" @end) @indent

(_
  "{"
  "}" @end) @indent

(_
  "("
  ")" @end) @indent

(function_definition) @start.function

(if_statement) @start.if

(elif_clause) @start.elif

(else_clause) @start.else

(for_statement) @start.for

(while_statement) @start.while

(case_statement) @start.case

(case_item) @start.case_item
