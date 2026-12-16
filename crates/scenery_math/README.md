# scenery_math

Prepare a whole LaTeX math expression once, then select its parts by
UTF-8 source range. The result contains Peniko font data and ordered
geometry in layout units with the origin on the left baseline and y down.
It can be retained for repeated drawing and seeking.

```rust
use scenery_math::{MathStyle, layout};

let eq = layout("a^2 + b^2 = c^2", 96.0, MathStyle::Display)?;
let term = eq.select(6..9); // b and its superscript
let exponent = eq.select(8..9);
# Ok::<(), scenery_math::MathError>(())
```

Use the sibling [MathRax fork](https://github.com/thelazylamaGit/mathrax)
at `../mathrax` relative to the Scenery repository with commit `fb80392`
or a compatible revision. Only the source-map
feature and its LaTeX prerequisite are enabled. No external TeX installation
or system fonts are needed. The [CPU test](tests/layout.rs) shows how to
paint the result through a Scenery sink. For animated display equations, enable the [canvas math feature](../scenery_motiongfx/README.md#display-equations).
Inline boxes in Parley remain [planned](../../docs/text-animation.md).

## Selections and limits

- Use math input without dollar signs. The tested subset includes terms,
  scripts, fractions, matrices, cancellation marks and CSS text colours.
  MathRax supports a subset of LaTeX. Unsupported diagnostics become
  errors, including unknown commands. Approximations remain drawable.
- Count each glyph, rectangle and path as one primitive in paint order.
  A run may contain multiple terms. Nested source parts overlap in the
  output. Selecting a whole fraction includes its rule. Selecting just
  the numerator leaves the rule out. A selection returns unique indices.
- The mapping describes visible expressions. A text command can map to
  several glyphs as one unit. Invisible spacing and styling wrappers may
  have no separate part. Cutting through a multi-digit number can leave
  the selection empty. Resolve ranges against each exact source snapshot.
- Inline mode gives a compact equation with its own ascent and descent.
  Position it at the surrounding baseline and include both in line spacing.

## Font

Latin Modern Math 1.959 by Bogusław Jackowski, Piotr Strzelczyk and Piotr
Pianowski is embedded unchanged from [TeX Live](https://ctan.org/pkg/lm-math).
The font has its own [GUST Font License](fonts/GUST-FONT-LICENSE.txt).
See its [README](fonts/README-Latin-Modern-Math.txt) and
[manifest](fonts/MANIFEST-Latin-Modern-Math.txt).
