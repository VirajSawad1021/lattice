; Where Enter indents in R: one level inside a bracket. The R extension Zed
; lists (github.com/ocsmit/zed-r, MIT) indents by these three rules, which are
; also the bracket rules of Zed's own languages.

(_
  "["
  "]" @end) @indent

(_
  "{"
  "}" @end) @indent

(_
  "("
  ")" @end) @indent
