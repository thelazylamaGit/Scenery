# Scenery Script

The scripting API for scenes, described once for every language: each
function is an entry in `functions()` with its name, parameters, result and
documentation. A language crate registers every entry and converts its values
to and from `Value`; `scenery_script_rhai` is the first.

A script runs once and only describes the scene, so nothing calls into it
while the scene plays. A value that changes over time is an expression
(`scenery_expr`), and misuse is an `Error`, never a panic.

See [the design](../../docs/scripting.md).
