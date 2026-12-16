# LaTeX layout comparison for Scenery

**Recommendation, 2026-12-16.** Start the [text animation MVP](../text-animation.md)
with MathRax 0.1.1 and Latin Modern Math. Require reliable source mapping
before committing to the integration. MathTeX is the alternative if that
extension proves invasive or broader LaTeX compatibility becomes essential.
The probes ran outside the workspace. The subsequent [scenery_math](../../crates/scenery_math/README.md)
implementation uses the MathRax fork and embedded Latin Modern Math.

## What the author will see

The same [Scenery CPU sink](../../crates/scenery_render_vello_cpu/README.md)
painted all three columns from positioned primitives. Rows 1–5 cover both
reference animations at their endpoints. All three engines produced glyphs
and a single rectangular rule for each complete sum. Neither example needed
general paths. These are static renders, with no interpolation or GPU test.

![Equations, substitutions, radicals, integral and summation, rows 1–9](equations.png)

![Matrices, accents, nested fractions, cases and aligned equations, rows 10–18](structures.png)

![Additional commands and error probes, rows 19–27](commands.png)

- MathRax and MathTeX used the same Latin Modern Math font. MathGlyph used
  its KaTeX faces. Compare spacing and shape placement with that difference
  in mind. Each cell scales down independently for long or tall formulae.
- MathRax laid out 24 of the 25 valid inputs without diagnostics. Row 19
  warned and printed the command name for \overrightarrow. Surface unsupported
  commands as errors against the authored source. The integral limits in row
  7 sit further from the sign than in the other columns.
- MathGlyph and MathTeX handled all 25 valid inputs in this sample. MathGlyph
  emitted paths in rows 11, 18 and 19. MathTeX assembled the decorations
  from glyphs and rules. The probe paints path fills and solid rules. It
  does not test dashed rules, strokes, multiple colours or all TeX macros.
- All three rejected the incomplete fraction in row 26. For the unknown
  command in row 27, MathRax returned a diagnostic and fallback text.
  MathTeX and MathGlyph returned errors. These counts capture diagnostics,
  not a guarantee of mathematical fidelity.

## Animation and source identity

| Engine | Output observed | Work for Scenery |
| --- | --- | --- |
| [MathRax 0.1.1](https://github.com/TortoTech/mathrax) | Font IDs, glyph IDs with baseline-relative positions, rules and optional path data. Internal nodes have some spans, [display items](https://github.com/TortoTech/mathrax/blob/main/src/display.rs) lose them. | Preserve a mapping through layout and flattening. Validate unsupported commands. |
| [MathGlyph 0.1.0](https://docs.rs/mathglyph/0.1.0/mathglyph/) with RaTeX 0.1.16 | Font names, character codes, offsets, lines and paths in em units. No source identity on the flat output. | Resolve the KaTeX face and map each character through its cmap. Subtract the reported ascent for baseline placement. Trace identity through the underlying RaTeX layout. |
| [MathTeX 0.2.0](https://docs.rs/crate/mathtex-engine/0.2.0) | Nested boxes with relative origins, glyph IDs, rules, primary and enclosing source ranges. | Accumulate parent positions, convert scaled points, skip invisible struts, retain source mappings and ship a matching format and fonts. No engine patch identified for the two examples. |
| [ReTeX/ReX](https://github.com/ReTeX/ReX/tree/7bd4efc0) | Revision 7bd4efc0 failed to build on stable Rust 1.100.0 in the STIX2 static_map derive macros. | Excluded from render and size results. Reconsider if a maintained compatible revision becomes available. |

MathTeX gave the strongest source data. In row 4 the three variables had
separate UTF-8 byte ranges 17..18, 27..28 and 29..30. The rule covered
21..37, the full fraction. The two inner variables also had that enclosing
range. A separate Greek alpha test returned 0..2 for the first symbol.
Scenery still needs to group the base and exponent in row 1. Primary ranges
can be coarser inside text runs, so use cluster information when available.

For the other engines, a **diagnostic experiment** wrapped terms in
\textcolor and compared the resulting geometry after removing colours.
The nine cases were a squared term, operators, all five grouped terms,
three separate variables, a whole fraction, its numerator, an exponent,
nested term and exponent, and a radical. MathRax preserved glyph positions,
sizes, metrics, ink bounds and rules in all nine. MathGlyph changed geometry
for the operators and the five groups. Colour annotations cannot reliably
express overlapping selections or preserve arbitrary authored colours.
Use them only as a probe.

### Proposed MathRax change

1. In the [parser](https://github.com/TortoTech/mathrax/blob/main/src/latex.rs),
   track the complete byte range for each selectable expression alongside
   token ranges. For example the current fraction span ends at the command
   name, before either argument. Include both arguments in its full range.
2. Carry a node identity through [layout](https://github.com/TortoTech/mathrax/blob/main/src/layout.rs).
   Associate generated primitives with their owner, including the fraction
   rule and radical bar. Retain ancestry so selecting a parent includes its
   children. Keep identity independent of colour.
3. Offer optional output mapping nodes to glyph subranges within runs and
   individual shapes. Account for adjacent glyphs merging into one run.
   Keep the ordinary layout path free of mapping allocations. Test identical
   output with mapping on and off. Aim for an upstreamable change.
4. Prove exact selection of every part in rows 1–5, including the second
   repeated variable, the numerator alone, and the entire fraction. Test
   nested selections, UTF-8, whitespace, author colours and invalid input.
   Revisit MathTeX if this needs a second parser or substantial duplication.

## Rendering boundary

- The math engine parses and lays out a complete formula in inline or
  display style, including scripts, spacing, stretchy assembly and rules.
  It supplies diagnostics and metrics. Never independently typeset pieces
  that must move together.
- Optional scenery_math prepares each endpoint once. Resolve fonts to
  Peniko font data, retain glyph IDs and positions, convert paths once,
  and keep metrics, source ranges and ownership outside the render sink.
- scenery_motiongfx matches parts and lowers transitions into MotionGfx.
  scenery_2d applies the sampled transforms and colours and emits ordered
  [glyphs, rectangles and paths](../../crates/scenery_render/src/sink.rs).
  Each renderer owns rasterization, clipping, blending and GPU caches.
  The MVP can use Vello today. Native wgpu text is a separate milestone.
- Later, Parley can reserve an inline box for a prepared expression.
  Align its baseline and budget descent below the line. Test wrapping
  and adjacent lines with fractions before shipping inline support.

## Isolated measurements

Windows x86-64 MSVC, rustc 1.100.0, release with fat LTO and one codegen
unit. Each binary accepted runtime arguments and passed layout output
through std::hint::black_box. The 116,736-byte base consumed arguments
only. The drawing harness was separate. These are raw executable sizes,
not predicted deltas for a linked Scenery application.

| Probe | Executable bytes | Added MiB | Embedded resources |
| --- | ---: | ---: | --- |
| MathRax | 1,275,392 | 1.10 | Latin Modern Math (733,736 bytes), only the latex feature enabled |
| MathGlyph | 2,121,728 | 1.91 | All 20 KaTeX TTF faces via FONT_FILES, headless defaults |
| MathTeX | 6,836,736 | 6.41 | 3,753,034-byte format, Latin Modern Math, Roman regular at 5, 7 and 10 pt and Roman bold at 10 pt |

A first MathTeX build with fewer fonts passed both examples but failed
on limits, trigonometric operators and text. The table uses the corrected
build. The engine crate's bake_format example prepared the format from
TeX Live data with article, amsmath, unicode-math and Latin Modern Math.
The runtime probe used an in-memory font loader and embedded format.
Rebake for the matching engine build. Verify redistribution terms for
any bundled assets before integration.

For a startup sanity check, seven fresh launches of each probe ran 101
distinct display equations, appending +0 through +100 to the sum in row 4
without spaces. The table shows median wall times measured inside main,
excluding process launch, drawing, font rasterization and format baking.
Setup includes loading font resources. The total includes setup and the
first layout. Each engine used its own default caching behaviour. These
are exploratory measurements on one machine, without controlling OS caches.

| Probe | Setup | First layout | Total through 101 layouts |
| --- | ---: | ---: | ---: |
| MathRax | 42 µs | 95 µs | 1.39 ms |
| MathGlyph | 24 µs | 364 µs | 2.47 ms |
| MathTeX | 59.84 ms | 23.11 ms | 2,247 ms |

Measure the integrated implementation separately using Scenery's existing
benchmark workflow before drawing performance conclusions about playback.

## Inputs in sheet order

~~~latex
a^2 + b^2 = c^2
a^2 = c^2 - b^2
1 + 2 + \cdots + n
1 + 2 + \cdots + n = \frac{n(n+1)}{2}
1 + 2 + \cdots + 100 = \frac{100(100+1)}{2}
x=\frac{-b\pm\sqrt{b^2-4ac}}{2a}
\int_{-\infty}^{\infty}e^{-x^2}\,dx=\sqrt{\pi}
\sum_{i=1}^{n}i=\frac{n(n+1)}{2}
\left(\frac{x^2+1}{y^2+1}\right)^2
A=\begin{pmatrix}a&b\\c&d\end{pmatrix}
\vec{F}=m\vec{a}
\hat{x}+\bar{y}+\dot{z}
\lim_{x\to0}\frac{\sin x}{x}=1
\frac{1}{1+\frac{1}{1+\frac{1}{x}}}
R(\theta)=\begin{bmatrix}\cos\theta&-\sin\theta\\\sin\theta&\cos\theta\end{bmatrix}
f(x)=\begin{cases}x^2&x>0\\0&x\leq0\end{cases}
\begin{aligned}x+y&=3\\x-y&=1\end{aligned}
\underbrace{a+\cdots+a}_{n}=na
\overline{AB}+\overrightarrow{CD}
\binom{n}{k}=\frac{n!}{k!(n-k)!}
\mathbb{R}^n\to\mathcal{P}(X)
\text{speed}=\frac{\text{distance}}{\text{time}}
\sqrt[3]{x^3+y^3}
\prod_{k=1}^n k=n!
\left\lVert x\right\rVert_2
\frac{a}{
\unknowncommand{x}
~~~
