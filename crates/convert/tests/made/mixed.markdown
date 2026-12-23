---
title: Mixed
tags: [a, b]
bibliography: refs.bib
---

# Report

Words with **strong**, *slanted*, `code | pipe` and [a link][site]. A note[^one] and another[^Two].

Use
---

- one
- two

  more of two

  ```sh
  echo hi
  ```
- [x] done
  1. first
  2. second [near](#report)

3) three
4) four

Table: Prices {#tab:prices}

| Name | Price |
|:-----|------:|
| [Tea][site] | 3 |
| Milk \| cream | `1` |

> quoted [^one]
> > deeper
>
> - in a list

> [!warning] Hot
> Take care.

![A hill](hill.png "Hill"){#fig:hill width=50%}

See @fig:hill, [@smith2020, p. 3] and [nothing](#nowhere).

$$
a^2 + b^2 = c^2
$$

Term
: Meaning
: Other meaning

Second term
: Third meaning [missing][gone]

```mermaid
flowchart TD
  A --> B
```

    indented code

<div align="center">
<b>Written</b> HTML
</div>

<!-- a comment -->

::: tip
Contained
:::

## Use

Last words, x^2^ and ==marked==, [[Report]] and https://example.org.

[site]: https://example.org/a "Site"

[^one]: The first note.

    It goes on.

[^two]: The second, with [a link][site].

***

## Use

The end ![small](data:image/png;base64,AAAA)
