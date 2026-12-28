# Scenery Expr

Calculations as data. An `Expr` is an immutable value built with operators
and a few functions; `Program::compile` turns one into flat instructions
that work out its value from its inputs' values.

```rust
use scenery_expr::{Expr, Input, InputId, Program, Type, Value, format};

let radius = Expr::from(Input::new(InputId(0), Type::Number));
let label = format("r = {:.2}", [&radius * 100.0]);
let program = Program::compile(&label)?;
let value = program.evaluate(|_| Some(Value::Number(3.0)));
assert_eq!(value, Some(Value::Text("r = 300.00".into())));
```

It depends on no other crate, and knows nothing about scenes: an input is
an ID, with an optional source that whoever made it can read back.
`scenery_motiongfx`'s feature `expr` connects inputs to signals and
properties. See [the design](../../docs/scripting.md).
