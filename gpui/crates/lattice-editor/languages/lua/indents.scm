; Where Enter indents in Lua: one level inside a bracket and inside a block up
; to its `end` (or a `repeat`'s `until`). Before that `end` is typed the block
; does not parse yet, and `config.toml`'s increase_indent_pattern indents the
; line after its opener instead. The Lua extension Zed lists
; (github.com/zed-extensions/lua, Apache-2.0).

(if_statement
  "end" @end) @indent

(do_statement
  "end" @end) @indent

(while_statement
  "end" @end) @indent

(for_statement
  "end" @end) @indent

(repeat_statement
  "until" @end) @indent

(function_declaration
  "end" @end) @indent

(function_definition
  "end" @end) @indent

(_
  "["
  "]" @end) @indent

(_
  "{"
  "}" @end) @indent

(_
  "("
  ")" @end) @indent
