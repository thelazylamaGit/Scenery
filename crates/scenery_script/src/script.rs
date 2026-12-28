//! [`Script`]: the state of one run of a script.
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

use scenery_expr::{Expr, InputId, Value as Fixed};
use scenery_motiongfx::canvas::{CompiledScene, Scene};

use crate::animation::AnySignal;
use crate::function::Cx;
use crate::{Animation, Callback, Error, Function, Object, Value};

/// What a language does for the API during a call.
pub trait Language {
    /// Call `callback`, a function of the script, with `arguments`.
    ///
    /// # Errors
    ///
    /// The script's error, as [`Error::Language`].
    fn call(
        &self,
        callback: &Callback,
        arguments: Vec<Value>,
    ) -> Result<Value, Error>;
}

/// One run of a script: its signals, and its scene. Shared by the functions
/// a language registers.
#[derive(Debug, Default)]
pub struct Script(Mutex<State>);

#[derive(Debug, Default)]
struct State {
    /// Every signal, by the input it is in expressions.
    signals: HashMap<InputId, AnySignal>,
    stage: Stage,
}

#[derive(Debug, Default)]
enum Stage {
    #[default]
    NoScene,
    Building(Box<Scene>),
    Compiled(Box<CompiledScene>),
    /// Compiling failed, or the scene was taken.
    Done,
}

impl Script {
    /// A script that hasn't run yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Call `function`. `language` is asked to call the script's own
    /// functions, during which it can call this again.
    ///
    /// # Errors
    ///
    /// Any misuse: the wrong arguments, or whatever the function refuses.
    pub fn call(
        &self,
        function: &Function,
        arguments: Vec<Value>,
        language: &dyn Language,
    ) -> Result<Value, Error> {
        let script = self;
        function.run(&Cx { script, language }, arguments)
    }

    /// The scene the script compiled, once it has run.
    ///
    /// # Errors
    ///
    /// [`Error::NotCompiled`] if it never called `compile`, or the scene
    /// was already taken.
    pub fn finish(&self) -> Result<CompiledScene, Error> {
        match std::mem::take(&mut self.state().stage) {
            Stage::Compiled(scene) => Ok(*scene),
            _ => Err(Error::NotCompiled),
        }
    }

    /// Held only while reading or changing the state, never while the
    /// script runs.
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().expect("the script's state isn't poisoned")
    }

    pub(crate) fn start_scene(&self) -> Result<(), Error> {
        let stage = &mut self.state().stage;
        if !matches!(stage, Stage::NoScene) {
            return Err(Error::SecondScene);
        }
        *stage = Stage::Building(Box::default());
        Ok(())
    }

    pub(crate) fn add(&self, object: Object) -> Result<(), Error> {
        self.with_scene(|scene| object.add_to(scene))?
    }

    pub(crate) fn with_scene<T>(
        &self,
        change: impl FnOnce(&mut Scene) -> T,
    ) -> Result<T, Error> {
        match &mut self.state().stage {
            Stage::Building(scene) => Ok(change(scene)),
            _ => Err(Error::AlreadyCompiled),
        }
    }

    pub(crate) fn compile(
        &self,
        animations: Vec<Animation>,
    ) -> Result<(), Error> {
        let stage = &mut self.state().stage;
        if !matches!(stage, Stage::Building(_)) {
            return Err(Error::AlreadyCompiled);
        }
        if let Stage::Building(scene) =
            std::mem::replace(stage, Stage::Done)
        {
            let compiled = Animation::compile(*scene, animations)?;
            *stage = Stage::Compiled(Box::new(compiled));
        }
        Ok(())
    }

    pub(crate) fn signal(&self, initial: Fixed) -> Expr {
        let signal = AnySignal::new(initial);
        let expr = signal.expr();
        if let Some(input) = expr.as_input() {
            self.state().signals.insert(input.id(), signal);
        }
        expr
    }

    /// The signal `expr` is, if it is one and not a calculation.
    pub(crate) fn as_signal(&self, expr: &Expr) -> Option<AnySignal> {
        let id = expr.as_input()?.id();
        self.state().signals.get(&id).cloned()
    }
}
