; Where Enter indents in Java: one level inside a bracket. The Java extension
; Zed lists (github.com/zed-extensions/java, Apache-2.0) indents by these
; three rules, which are also the bracket rules of Zed's own languages.

(_
  "{"
  "}" @end) @indent

(_
  "["
  "]" @end) @indent

(_
  "("
  ")" @end) @indent
