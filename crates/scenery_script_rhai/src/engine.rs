//! The Rhai engine scripts run in.
use std::any::{Any, TypeId};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rhai::module_resolvers::DummyModuleResolver;
use rhai::{
    Dynamic, Engine, EvalAltResult, FnPtr, ImmutableString, Module,
    NativeCallContext, OptimizationLevel,
};
use scenery_script::{
    Callback, Error, Function, Language, Script, Unrecorded, Value,
    Warning, eases, function, functions, presets,
};

use crate::convert::{
    Animated, EXPRESSION, Opaque, to_dynamic, to_value,
};
use crate::error::{Log, Mistake};

/// How much a script can do before it is taken to never end.
///
/// Closures that capture one another are dropped by recursion, and each
/// operation can nest them further: at worst found, by 150 bytes of stack.
/// Raising this needs a larger [`STACK`](crate::STACK).
const MAX_OPERATIONS: u64 = 1_000_000;
/// How long a script can take, for operations that are slow each time.
const MAX_TIME: Duration = Duration::from_secs(10);
/// How deep a line's calls and operators can nest, on its own and in a
/// function. Every method of a chain counts. Rhai's own limits are lower,
/// and lower still in debug builds.
const MAX_NESTING: (usize, usize) = (128, 64);
/// The most values in one list or map, with those inside them.
///
/// Nested lists take time by the square of this: a script that nests one
/// without end is stopped in a second or two.
const MAX_LIST: usize = 5_000;
/// The longest text, in bytes.
const MAX_TEXT: usize = 100_000;
/// How deep a script's functions can call one another.
const MAX_CALLS: usize = 32;

/// The operators, and the functions that do the same.
const OPERATORS: [(&str, &str); 10] = [
    ("+", "add"),
    ("-", "sub"),
    ("*", "mul"),
    ("/", "div"),
    ("<", "lt"),
    ("<=", "le"),
    (">", "gt"),
    (">=", "ge"),
    ("==", "eq"),
    ("!=", "ne"),
];

/// An engine with the whole API, calling into `script`. What Rhai can't
/// report as an error goes to `log`.
pub(crate) fn new(script: &Arc<Script>, log: &Arc<Log>) -> Engine {
    let mut engine = Engine::new();
    engine
        // It drops a condition with nothing to do, and its mistake.
        .set_optimization_level(OptimizationLevel::None)
        .set_max_operations(MAX_OPERATIONS)
        .set_max_expr_depths(MAX_NESTING.0, MAX_NESTING.1)
        .set_max_array_size(MAX_LIST)
        .set_max_map_size(MAX_LIST)
        .set_max_string_size(MAX_TEXT)
        .set_max_call_levels(MAX_CALLS)
        .set_module_resolver(DummyModuleResolver::new())
        // Quietly takes its default for a value that changes.
        .disable_symbol("switch")
        // Copies grow without a limit; closures still capture.
        .disable_symbol("curry")
        // Its errors would have positions in the evaluated text.
        .disable_symbol("eval")
        .register_type_with_name::<Animated>(EXPRESSION)
        .register_type_with_name::<Opaque>("scene value");

    let start = Instant::now();
    engine.on_progress(move |_| {
        (start.elapsed() > MAX_TIME).then_some(Dynamic::UNIT)
    });

    let any = TypeId::of::<Dynamic>();
    let animated = TypeId::of::<Animated>();
    let mut register = |name, function, types: &[TypeId]| {
        let (script, log) = (Arc::clone(script), Arc::clone(log));
        engine.register_raw_fn(
            name,
            types,
            move |context, arguments| {
                call(&context, &script, &log, function, arguments)
            },
        );
    };
    for function in functions() {
        if function.module().is_some() {
            continue;
        }
        let types = vec![any; function.parameters().len()];
        register(function.name(), function, &types);
    }
    let operator = |name| {
        function(name).expect("every operator's function is listed")
    };
    for (symbol, name) in OPERATORS {
        let function = operator(name);
        register(symbol, function, &[animated, any]);
        register(symbol, function, &[any, animated]);
    }
    register("-", operator("neg"), &[animated]);
    // Rhai's own answer for a type it doesn't know is always `false`.
    for (symbol, name) in [("==", "eq"), ("!=", "ne")] {
        let opaque = TypeId::of::<Opaque>();
        register(symbol, operator(name), &[opaque, opaque]);
    }

    properties::<Opaque>(&mut engine, script, log);
    properties::<Animated>(&mut engine, script, log);

    refuse(&mut engine, log);
    engine.register_static_module("ease", ease_module().into());
    engine.register_static_module("presets", presets_module().into());
    for (name, module) in function_modules(script, log) {
        engine.register_static_module(name, module.into());
    }
    engine
}

/// The functions that are in modules, as `Spring::timed`.
fn function_modules(
    script: &Arc<Script>,
    log: &Arc<Log>,
) -> BTreeMap<&'static str, Module> {
    let mut modules = BTreeMap::new();
    for function in functions() {
        let Some(module) = function.module() else {
            continue;
        };
        // Rhai takes functions of any number of parameters only outside
        // modules.
        assert_eq!(
            function.parameters().len(),
            1,
            "`{module}::{}` takes one argument",
            function.name()
        );
        let (script, log) = (Arc::clone(script), Arc::clone(log));
        modules
            .entry(module)
            .or_insert_with(Module::new)
            .set_native_fn(
                function.name(),
                move |context: NativeCallContext<'_>,
                      mut argument: Dynamic| {
                    let mut arguments = [&mut argument];
                    call(
                        &context,
                        &script,
                        &log,
                        function,
                        &mut arguments,
                    )
                },
            );
    }
    modules
}

/// Let a `T` have properties, as `dot.radius`: any name after a dot that
/// isn't a call.
fn properties<T: Any + Clone + Send + Sync>(
    engine: &mut Engine,
    script: &Arc<Script>,
    log: &Arc<Log>,
) {
    let property = function("property").expect("it is listed");
    let (script, log) = (Arc::clone(script), Arc::clone(log));
    engine.register_indexer_get(
        move |context: NativeCallContext<'_>,
              of: &mut T,
              name: ImmutableString| {
            let mut arguments =
                [Dynamic::from(of.clone()), name.into()];
            let mut arguments = arguments.each_mut();
            call(&context, &script, &log, property, &mut arguments)
        },
    );
}

/// Call `function` of the API with Rhai's arguments.
fn call(
    context: &NativeCallContext<'_>,
    script: &Script,
    log: &Arc<Log>,
    function: &Function,
    arguments: &mut [&mut Dynamic],
) -> Result<Dynamic, Box<EvalAltResult>> {
    let position = context.call_position();
    let fail = |error: Dynamic| {
        Box::new(EvalAltResult::ErrorRuntime(error, position))
    };
    let arguments = arguments
        .iter()
        .map(|argument| {
            to_value(argument).ok_or_else(|| {
                let name = function.name();
                let kind = context
                    .engine()
                    .map_type_name(argument.type_name());
                fail(Dynamic::from(Mistake::new(format!(
                    "`{name}` can't take this {kind}"
                ))))
            })
        })
        .collect::<Result<_, _>>()?;
    script
        .call(function, arguments, &Rhai { context, log })
        .map(|value| to_dynamic(value, log, position))
        .map_err(|error| fail(Dynamic::from(error)))
}

/// Calls the script's closures.
struct Rhai<'a> {
    context: &'a NativeCallContext<'a>,
    log: &'a Arc<Log>,
}

impl Language for Rhai<'_> {
    fn call(
        &self,
        callback: &Callback,
        arguments: Vec<Value>,
    ) -> Result<Value, Error> {
        let position = self.context.call_position();
        let arguments: Vec<Dynamic> = arguments
            .into_iter()
            .map(|value| to_dynamic(value, self.log, position))
            .collect();
        let function = callback
            .get::<FnPtr>()
            .expect("`to_value` makes every callback");
        let result = function
            .call_raw(self.context, None, arguments)
            .map_err(|error| Error::Language(Arc::new(*error)))?;
        // The function that called back refuses what isn't a value.
        Ok(to_value(&result).unwrap_or(Value::Nothing))
    }

    fn warn(&self, warning: Warning) {
        self.log.warn(warning, self.context.call_position());
    }

    fn fine(&self, warning: Warning) {
        self.log.fine(warning, self.context.call_position());
    }
}

/// Take over the functions that would freeze a value without an error.
fn refuse(engine: &mut Engine, log: &Arc<Log>) {
    for name in ["to_string", "to_debug", "print", "debug"] {
        let log = Arc::clone(log);
        engine.register_fn(
            name,
            move |context: NativeCallContext<'_>,
                  _: &mut Animated| {
                log.record(Unrecorded::Text, context.call_position());
                // The run fails at its end.
                String::new()
            },
        );
    }
    // These two aren't symbols, so can't be disabled.
    let unavailable = |name: &str, position| {
        let message = format!("`{name}` can't be used in a scene");
        Box::new(EvalAltResult::ErrorRuntime(
            Dynamic::from(Mistake::new(message)),
            position,
        ))
    };
    engine.register_raw_fn(
        "to_json",
        [TypeId::of::<rhai::Map>()],
        move |context, _| -> Result<Dynamic, _> {
            Err(unavailable("to_json", context.call_position()))
        },
    );
    for type_id in [TypeId::of::<i64>(), TypeId::of::<f64>()] {
        engine.register_raw_fn(
            "sleep",
            [type_id],
            move |context, _| -> Result<Dynamic, _> {
                Err(unavailable("sleep", context.call_position()))
            },
        );
    }
}

/// `ease::linear`, and `ease::cubic::ease_in_out` and the like.
fn ease_module() -> Module {
    let mut module = Module::new();
    let mut families = BTreeMap::new();
    for ease in eases() {
        let curve = Dynamic::from(Opaque(Value::Ease(ease.curve)));
        match ease.family {
            Some(family) => families
                .entry(family)
                .or_insert_with(Module::new)
                .set_var(ease.name, curve),
            None => module.set_var(ease.name, curve),
        };
    }
    for (family, curves) in families {
        module.set_sub_module(family, curves);
    }
    module
}

/// `presets::SNAPPY` and the like.
fn presets_module() -> Module {
    let mut module = Module::new();
    for preset in presets() {
        let spring = Opaque(Value::Spring(preset.spring));
        module.set_var(preset.name, Dynamic::from(spring));
    }
    module
}
