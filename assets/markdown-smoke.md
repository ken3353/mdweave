# Markdown smoke check

Move the caret into a line in Hybrid to reveal and edit its Markdown source.

## Inline formatting

**Bold**, *italic*, `inline code`, ~~strikethrough~~, and [a link](https://example.com).

Setext heading
--------------

## Lists

- Ordinary bullet
  - Nested bullet
    - Third level
- Ordinary sibling
- [ ] Incomplete task without an extra bullet
- [x] Complete task without an extra bullet
  - [ ] Nested task
  - Ordinary nested sibling
- Ordinary bullet after tasks

7. Numbered item starts at seven
1. This item displays eight

   3. Nested numbering starts at three
   1. This nested item displays four
1. This item displays nine

## Table

| Feature | Status | Count |
| :------ | :----: | ----: |
| Lists | Ready | 7 |
| A longer label | Checked | 123 |
| 中文 and **bold** | Ready | 42 |

## Fenced code

```rust
fn main() {
    println!("Markdown smoke check");
}
```

## Quotes and rule

> Quoted text with **bold**.
> A second quoted line.
>
> > Nested quote.
>
> Outer quote continues after nesting.
>
> - Ordinary quoted bullet
> - [ ] Quoted task

---

## Local image

![MdWeave icon](icon.png)

The image above resolves relative to this Markdown file.
