# Kitchen Sink

This fixture exercises every feature rtfm renders. It is the manual check for
each milestone.

## Inline styles

Plain text, *emphasis*, **strong**, `inline code`, ~~struck through~~, and a
[local link](./linked.md) next to an [external link](https://example.com).

A very long paragraph checks the wrapping code, because a break opportunity can
fall between two spans such as **bold**text with no space at the boundary, and
the wrapper must not drop or duplicate a single character while it reflows.

## Lists

- First item
- Second item
  - Nested item
  - Another nested item
    - Third level
- Third item

1. Ordered one
2. Ordered two
   1. Nested ordered
3. Ordered three

- [ ] An open task
- [x] A finished task

## Blockquote

> A quote consumes width with its prefix.
>
> > A nested quote consumes more, so the budget must shrink as it nests.

## Code

```rust
fn main() {
    // A long line in a code block must clip horizontally rather than wrap, because breaking it would change the meaning.
    println!("hello");
}
```

## Table

| Feature | Status | Notes |
|---|:---:|---:|
| Markdown | done | core |
| Math | done | inline only |
| Mermaid | partial | flowcharts only |

## Math

Inline math such as $x^2 + \alpha$ sits in a sentence, and $H_2O$ uses a
subscript.

Display math stands alone:

$$\sum_{i=0}^{n} \frac{a}{b} = \sqrt{x}$$

## Mermaid — supported

```mermaid
graph LR; A[Build] --> B[Test] --> C[Deploy]
```

## Mermaid — unsupported, must fall back

```mermaid
sequenceDiagram
    Alice->>Bob: Hello Bob
    Bob-->>Alice: Hi Alice
```

## Unicode width

Wide characters: 日本語のテキスト
Emoji with a zero-width joiner: 👩‍💻 and a family 👨‍👩‍👧‍👦

## Rule

---

The end.
