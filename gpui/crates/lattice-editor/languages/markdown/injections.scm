; A run of inline text goes to the inline grammar only when it holds a
; character one of the inline highlights starts with (an emphasis mark `*` or
; `_`, a code span's backtick, a link's or an image's `[`, an autolink's `<`):
; a run with none parses to nothing styled, and parsing every run cost as much
; memory again as the block tree (about 70 MB for 2 MB of prose). A capture
; added to ../markdown-inline/highlights.scm adds its opening character here.
((inline) @injection.content
  (#match? @injection.content "[*_`\\[<]")
  (#set! injection.language "markdown-inline"))

; A fenced block names its own language (LaTeX is the one the app has, as
; `latex` or `tex`).
(fenced_code_block
  (info_string
    (language) @injection.language)
  (code_fence_content) @injection.content)
