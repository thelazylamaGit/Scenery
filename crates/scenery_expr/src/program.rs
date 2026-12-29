//! [`Program`]: an expression compiled to instructions over numbered slots.
//!
//! Every value but text fits a [`Slot`], and texts have slots of their own.
//! Constants come first, then inputs, then each instruction's result.
use std::collections::HashMap;
use std::sync::Arc;

use crate::expr::Node;
use crate::operation::{Comparison, Operation};
use crate::template::Template;
use crate::{Expr, ExprError, Input, InputId, Type, Value};

/// A number, bool, point or colour, as bits. A number or bool is in the
/// first half; what the second half then holds means nothing.
type Slot = [u64; 2];
type TextSlot = Option<Arc<str>>;

/// Most programs fit this many slots on the stack; see [`Program::evaluate`].
const FEW: usize = 16;
const MANY: usize = 128;
const TEXTS: usize = 4;

/// An expression compiled for working out its value many times.
///
/// Compiling works out what doesn't depend on an input, does repeated
/// operations once and leaves out what the result doesn't need.
#[derive(Clone, Debug)]
pub struct Program {
    constants: Box<[Slot]>,
    text_constants: Box<[TextSlot]>,
    /// Each input, with the slot its value goes in.
    inputs: Box<[(Input, u32)]>,
    instructions: Box<[Instruction]>,
    /// How many slots the instructions use.
    slots: usize,
    text_slots: usize,
    output: (Type, u32),
}

#[derive(Clone, Debug)]
struct Instruction {
    code: Code,
    /// The slot, or text slot, it writes.
    to: u32,
    /// The slots it reads.
    from: [u32; 3],
}

/// Numbers and points share the codes that treat both halves alike.
#[derive(Clone, Debug)]
enum Code {
    Add,
    Sub,
    /// The first times the second, a number.
    Scale,
    /// The first divided by the second, a number.
    Div,
    Neg,
    Sin,
    Cos,
    Vector,
    X,
    Y,
    Lerp,
    LerpColor,
    Select,
    SelectText,
    Compare(Comparison),
    Format(Arc<Template>, Box<[u32]>),
}

fn halves(slot: Slot) -> [f64; 2] {
    slot.map(f64::from_bits)
}

fn zip(a: Slot, b: Slot, f: impl Fn(f64, f64) -> f64) -> Slot {
    let ([a0, a1], [b0, b1]) = (halves(a), halves(b));
    [f(a0, b0), f(a1, b1)].map(f64::to_bits)
}

fn number(slot: Slot) -> f64 {
    f64::from_bits(slot[0])
}

fn color(slot: Slot) -> [f32; 4] {
    // The low half of each pair, then the high half.
    let part =
        |half: u64, by: u32| f32::from_bits((half >> by) as u32);
    let [a, b] = slot;
    [part(a, 0), part(a, 32), part(b, 0), part(b, 32)]
}

fn color_slot(color: [f32; 4]) -> Slot {
    let [r, g, b, a] = color.map(|part| u64::from(part.to_bits()));
    [r | g << 32, b | a << 32]
}

/// Blends as `peniko` does: multiplied by alpha, so a colour fades to a
/// transparent one without picking up its hue.
fn lerp_color(start: Slot, end: Slot, t: f32) -> Slot {
    let multiplied = |slot| {
        let [r, g, b, a] = color(slot);
        [r * a, g * a, b * a, a]
    };
    let (start, end) = (multiplied(start), multiplied(end));
    let [r, g, b, a]: [f32; 4] = std::array::from_fn(|part| {
        start[part] + t * (end[part] - start[part])
    });
    let by = if a == 0.0 { 1.0 } else { 1.0 / a };
    color_slot([r * by, g * by, b * by, a])
}

impl Instruction {
    #[inline]
    fn run(&self, slots: &mut [Slot], texts: &mut [TextSlot]) {
        let [a, b, c] = self.from.map(|index| index as usize);
        let to = self.to as usize;
        slots[to] = match &self.code {
            Code::Add => zip(slots[a], slots[b], |a, b| a + b),
            Code::Sub => zip(slots[a], slots[b], |a, b| a - b),
            Code::Scale => {
                let by = number(slots[b]);
                halves(slots[a]).map(|half| (half * by).to_bits())
            }
            Code::Div => {
                let by = number(slots[b]);
                halves(slots[a]).map(|half| (half / by).to_bits())
            }
            Code::Neg => {
                halves(slots[a]).map(|half| (-half).to_bits())
            }
            Code::Sin => [number(slots[a]).sin().to_bits(), 0],
            Code::Cos => [number(slots[a]).cos().to_bits(), 0],
            Code::Vector => [slots[a][0], slots[b][0]],
            Code::X => [slots[a][0], 0],
            Code::Y => [slots[a][1], 0],
            Code::Lerp => {
                let t = number(slots[c]);
                zip(slots[a], slots[b], |a, b| a + (b - a) * t)
            }
            Code::LerpColor => {
                let t = number(slots[c]) as f32;
                lerp_color(slots[a], slots[b], t)
            }
            Code::Select => {
                slots[if number(slots[a]) != 0.0 { b } else { c }]
            }
            Code::Compare(how) => {
                let (a, b) = (number(slots[a]), number(slots[b]));
                bool_slot(match how {
                    Comparison::Less => a < b,
                    Comparison::LessOrEqual => a <= b,
                    Comparison::Greater => a > b,
                    Comparison::GreaterOrEqual => a >= b,
                    Comparison::Equal => a == b,
                    Comparison::NotEqual => a != b,
                })
            }
            Code::SelectText => {
                let from =
                    if number(slots[a]) != 0.0 { b } else { c };
                texts[to] = texts[from].clone();
                return;
            }
            Code::Format(template, numbers) => {
                let numbers = numbers
                    .iter()
                    .map(|&index| number(slots[index as usize]));
                texts[to] = Some(template.fill(numbers).into());
                return;
            }
        };
    }
}

fn bool_slot(value: bool) -> Slot {
    [f64::from(u8::from(value)).to_bits(), 0]
}

/// Put `value` in slot `index` of its kind.
fn store(
    value: Value,
    index: u32,
    slots: &mut [Slot],
    texts: &mut [TextSlot],
) {
    let index = index as usize;
    slots[index] = match value {
        Value::Number(number) => [number.to_bits(), 0],
        Value::Bool(value) => bool_slot(value),
        Value::Vector(point) => point.map(f64::to_bits),
        Value::Color(color) => color_slot(color),
        Value::Text(text) => {
            texts[index] = Some(text);
            return;
        }
    };
}

/// Take the value of `value_type` out of slot `index` of its kind.
fn load(
    value_type: Type,
    index: u32,
    slots: &[Slot],
    texts: &mut [TextSlot],
) -> Option<Value> {
    let index = index as usize;
    Some(match value_type {
        Type::Number => Value::Number(number(slots[index])),
        Type::Bool => Value::Bool(number(slots[index]) != 0.0),
        Type::Vector => Value::Vector(halves(slots[index])),
        Type::Color => Value::Color(color(slots[index])),
        Type::Text => Value::Text(texts[index].take()?),
    })
}

impl Program {
    /// Compile `expr`.
    ///
    /// # Errors
    ///
    /// The first mistake made building it, as from
    /// [`Expr::value_type`].
    pub fn compile(expr: &Expr) -> Result<Self, ExprError> {
        expr.value_type()?;
        let mut terms = Terms::default();
        let root = terms.add(expr);
        Ok(terms.emit(root))
    }

    /// The inputs its value depends on.
    pub fn inputs(&self) -> impl ExactSizeIterator<Item = &Input> {
        self.inputs.iter().map(|(input, _)| input)
    }

    /// The type of its value.
    #[must_use]
    pub fn value_type(&self) -> Type {
        self.output.0
    }

    /// Its value, where `read` gives the value of the input at each index
    /// of [`inputs`](Self::inputs). `None` if `read` returns `None`, or a
    /// value of another type than the input's.
    ///
    /// Allocates only for texts, and for programs of over 128 values.
    pub fn evaluate(
        &self,
        read: impl FnMut(usize) -> Option<Value>,
    ) -> Option<Value> {
        // Slots on the stack keep evaluation free of locks and shared
        // scratch, so a program can be used from any thread.
        if self.slots <= FEW {
            self.with_texts(read, &mut [[0; 2]; FEW])
        } else if self.slots <= MANY {
            self.with_texts(read, &mut [[0; 2]; MANY])
        } else {
            self.with_texts(read, &mut vec![[0; 2]; self.slots])
        }
    }

    fn with_texts(
        &self,
        read: impl FnMut(usize) -> Option<Value>,
        slots: &mut [Slot],
    ) -> Option<Value> {
        if self.text_slots == 0 {
            self.run(read, slots, &mut [])
        } else if self.text_slots <= TEXTS {
            self.run(read, slots, &mut [const { None }; TEXTS])
        } else {
            self.run(read, slots, &mut vec![None; self.text_slots])
        }
    }

    fn run(
        &self,
        mut read: impl FnMut(usize) -> Option<Value>,
        slots: &mut [Slot],
        texts: &mut [TextSlot],
    ) -> Option<Value> {
        slots[..self.constants.len()]
            .copy_from_slice(&self.constants);
        texts[..self.text_constants.len()]
            .clone_from_slice(&self.text_constants);
        for (index, (input, slot)) in self.inputs.iter().enumerate() {
            let value = read(index)?;
            if value.value_type() != input.value_type() {
                return None;
            }
            store(value, *slot, slots, texts);
        }
        for instruction in &self.instructions {
            instruction.run(slots, texts);
        }
        let (value_type, slot) = self.output;
        load(value_type, slot, slots, texts)
    }
}

/// The distinct parts of an expression, each after those it uses.
#[derive(Default)]
struct Terms {
    terms: Vec<Term>,
    known: HashMap<Key, usize>,
}

struct Term {
    value_type: Type,
    kind: TermKind,
}

enum TermKind {
    Constant(Value),
    Input(Input),
    Apply(Operation, Vec<usize>),
}

/// What makes two terms the same. Numbers compare by their bits, so `0.0`
/// and `-0.0` stay apart.
#[derive(PartialEq, Eq, Hash)]
enum Key {
    Constant(Type, Slot),
    Text(Arc<str>),
    Input(InputId, Type),
    Apply(Operation, Vec<usize>),
}

impl Terms {
    /// Add `root` and everything it uses. Walks with a list rather than by
    /// recursion, as an expression can be deeper than the stack.
    fn add(&mut self, root: &Expr) -> usize {
        let mut done: HashMap<*const Node, usize> = HashMap::new();
        let mut pending = vec![root];
        while let Some(&expr) = pending.last() {
            let node: *const Node = expr.node();
            if done.contains_key(&node) {
                pending.pop();
                continue;
            }
            let term = match expr.node() {
                Node::Constant(value) => self.constant(value.clone()),
                Node::Input(input) => self.input(input.clone()),
                Node::Apply {
                    operation,
                    operands,
                    value_type,
                    ..
                } => {
                    let waiting = pending.len();
                    let mut terms =
                        Vec::with_capacity(operands.len());
                    for operand in operands {
                        let node: *const Node = operand.node();
                        match done.get(&node) {
                            Some(&term) => terms.push(term),
                            None => pending.push(operand),
                        }
                    }
                    if pending.len() > waiting {
                        continue;
                    }
                    self.apply(operation, terms, *value_type)
                }
                Node::Invalid(_) => {
                    unreachable!("a valid expression has valid parts")
                }
            };
            done.insert(node, term);
            pending.pop();
        }
        done[&std::ptr::from_ref(root.node())]
    }

    fn intern(&mut self, key: Key, term: Term) -> usize {
        *self.known.entry(key).or_insert_with(|| {
            self.terms.push(term);
            self.terms.len() - 1
        })
    }

    fn constant(&mut self, value: Value) -> usize {
        let value_type = value.value_type();
        let key = if let Value::Text(text) = &value {
            Key::Text(text.clone())
        } else {
            let mut slot = [[0; 2]];
            store(value.clone(), 0, &mut slot, &mut []);
            Key::Constant(value_type, slot[0])
        };
        let kind = TermKind::Constant(value);
        self.intern(key, Term { value_type, kind })
    }

    fn input(&mut self, input: Input) -> usize {
        let value_type = input.value_type();
        let key = Key::Input(input.id(), value_type);
        let kind = TermKind::Input(input);
        self.intern(key, Term { value_type, kind })
    }

    fn apply(
        &mut self,
        operation: &Operation,
        operands: Vec<usize>,
        value_type: Type,
    ) -> usize {
        if let (Operation::Select, &[condition, then, otherwise]) =
            (operation, &operands[..])
            && let TermKind::Constant(Value::Bool(condition)) =
                self.terms[condition].kind
        {
            return if condition { then } else { otherwise };
        }
        let key = Key::Apply(operation.clone(), operands.clone());
        if let Some(&term) = self.known.get(&key) {
            return term;
        }
        let constant = operands.iter().all(|&operand| {
            matches!(self.terms[operand].kind, TermKind::Constant(_))
        });
        let kind = TermKind::Apply(operation.clone(), operands);
        self.terms.push(Term { value_type, kind });
        let term = self.terms.len() - 1;
        if constant {
            // Worked out by the program itself, so it can't differ from
            // what sampling would have given.
            let value = self
                .emit(term)
                .evaluate(|_| None)
                .expect("a program without inputs has a value");
            self.terms.pop();
            let term = self.constant(value);
            self.known.insert(key, term);
            return term;
        }
        self.known.insert(key, term);
        term
    }

    /// The program for term `root`, with only the terms it needs.
    fn emit(&self, root: usize) -> Program {
        // Operands come before what uses them, so going up in order visits
        // each term once its operands have slots.
        let mut needed = vec![root];
        let mut slots: HashMap<usize, u32> = HashMap::new();
        let mut next = 0;
        while let Some(&term) = needed.get(next) {
            next += 1;
            if let TermKind::Apply(_, operands) =
                &self.terms[term].kind
            {
                for &operand in operands {
                    if slots.insert(operand, 0).is_none() {
                        needed.push(operand);
                    }
                }
            }
        }
        needed.sort_unstable();

        let (mut count, mut text_count) = (0, 0);
        let mut place = |term: usize| {
            let text = self.terms[term].value_type == Type::Text;
            let count =
                if text { &mut text_count } else { &mut count };
            slots.insert(term, *count);
            *count += 1;
            *count - 1
        };
        let mut constants = Vec::new();
        let mut text_constants = Vec::new();
        for &term in &needed {
            if let TermKind::Constant(value) = &self.terms[term].kind
            {
                place(term);
                if let Value::Text(text) = value {
                    text_constants.push(Some(text.clone()));
                } else {
                    let mut slot = [[0; 2]];
                    store(value.clone(), 0, &mut slot, &mut []);
                    constants.extend(slot);
                }
            }
        }
        let mut inputs = Vec::new();
        for &term in &needed {
            if let TermKind::Input(input) = &self.terms[term].kind {
                inputs.push((input.clone(), place(term)));
            }
        }
        for &term in &needed {
            if let TermKind::Apply(..) = &self.terms[term].kind {
                place(term);
            }
        }
        let instructions = needed
            .iter()
            .filter_map(|&term| match &self.terms[term].kind {
                TermKind::Apply(operation, operands) => {
                    Some(self.instruction(
                        term, operation, operands, &slots,
                    ))
                }
                _ => None,
            })
            .collect();
        Program {
            constants: constants.into(),
            text_constants: text_constants.into(),
            inputs: inputs.into(),
            instructions,
            slots: count as usize,
            text_slots: text_count as usize,
            output: (self.terms[root].value_type, slots[&root]),
        }
    }

    fn instruction(
        &self,
        term: usize,
        operation: &Operation,
        operands: &[usize],
        slots: &HashMap<usize, u32>,
    ) -> Instruction {
        let value_type = self.terms[term].value_type;
        let is_number = |operand: usize| {
            self.terms[operand].value_type == Type::Number
        };
        let mut from = [0; 3];
        let code = match operation {
            Operation::Format(template) => Code::Format(
                template.clone(),
                operands.iter().map(|term| slots[term]).collect(),
            ),
            _ => {
                for (from, term) in from.iter_mut().zip(operands) {
                    *from = slots[term];
                }
                match operation {
                    Operation::Add => Code::Add,
                    Operation::Sub => Code::Sub,
                    Operation::Mul => {
                        if !is_number(operands[1]) {
                            from.swap(0, 1);
                        }
                        Code::Scale
                    }
                    Operation::Div => Code::Div,
                    Operation::Neg => Code::Neg,
                    Operation::Sin => Code::Sin,
                    Operation::Cos => Code::Cos,
                    Operation::Vector => Code::Vector,
                    Operation::X => Code::X,
                    Operation::Y => Code::Y,
                    Operation::Lerp if value_type == Type::Color => {
                        Code::LerpColor
                    }
                    Operation::Lerp => Code::Lerp,
                    Operation::Select if value_type == Type::Text => {
                        Code::SelectText
                    }
                    Operation::Select => Code::Select,
                    Operation::Compare(how) => Code::Compare(*how),
                    Operation::Format(_) => unreachable!("above"),
                }
            }
        };
        Instruction {
            code,
            to: slots[&term],
            from,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{format, select};

    fn input(id: u64) -> Expr {
        Input::new(InputId(id), Type::Number).into()
    }

    /// How many constants, inputs and instructions `expr` compiles to.
    fn size(expr: &Expr) -> (usize, usize, usize) {
        let program = Program::compile(expr).unwrap();
        (
            program.constants.len() + program.text_constants.len(),
            program.inputs.len(),
            program.instructions.len(),
        )
    }

    #[test]
    fn constants_are_worked_out_once() {
        let two_pi = Expr::from(2.0) * 3.0 + 1.0;
        assert_eq!(size(&two_pi), (1, 0, 0));
        assert_eq!(size(&(input(0) * two_pi)), (1, 1, 1));
        assert_eq!(size(&format("{}", [1.0.into()])), (1, 0, 0));
    }

    #[test]
    fn repeated_operations_run_once() {
        // Built twice, so only their contents are the same.
        let square = || input(0) * input(0);
        assert_eq!(size(&(square() + square())), (0, 1, 2));
        // The order of a product's operands is kept.
        assert_eq!(size(&(input(0) * 2.0 + 2.0 * input(0))).2, 3);
    }

    #[test]
    fn what_a_fixed_choice_leaves_out_is_dropped() {
        let choice = select(true, input(0) + 1.0, input(1).sin());
        assert_eq!(size(&choice), (1, 1, 1));
    }

    #[test]
    fn zeros_of_either_sign_stay_apart() {
        let sum = vector_of(0.0, -0.0);
        let value =
            Program::compile(&sum).unwrap().evaluate(|_| None);
        let Some(Value::Vector([x, y])) = value else {
            panic!("a point, not {value:?}")
        };
        assert!(x.is_sign_positive() && y.is_sign_negative());
    }

    fn vector_of(x: f64, y: f64) -> Expr {
        crate::vector(x, y)
    }

    #[test]
    fn programs_can_be_shared_between_threads() {
        fn shared<T: Send + Sync>() {}
        shared::<Program>();
        shared::<Expr>();
    }
}
