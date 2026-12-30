//! The parser shared by the generated implementations.
//!
//! It is not generic over the parsed structs. Each command is a constant [`Syntax`] table, and the
//! generated code only stores the values in the fields and builds the struct. Thus each struct and
//! subcommand adds little code.

use crate::__private::any;
use crate::input::{Arg, Input, arg, opt, unexpected_argument, unknown_subcommand};
use crate::parsing::{accepts_value, is_number, negative_number};
use crate::suggest::closest;
use crate::{Error, Opt};
use core::cell::Cell;

/// The option takes a value.
pub const VALUE: u8 = 1;
/// The argument is positional.
pub const POSITIONAL: u8 = 2;
/// The argument accepts several occurrences.
pub const MULTIPLE: u8 = 4;
/// The option takes the next argument as its value, even with a leading hyphen.
pub const HYPHEN: u8 = 8;
/// The argument accepts negative numbers.
pub const NEGATIVE: u8 = 16;
/// The positional argument only takes the arguments given after `--`.
pub const LAST: u8 = 32;
/// The option is also accepted after a subcommand.
pub const GLOBAL: u8 = 64;

/// What the parser must know about one argument.
#[derive(Debug, Clone, Copy)]
pub struct Argument {
    /// The name of an option in errors, empty for a positional argument.
    pub name: &'static str,
    /// The short name and aliases.
    pub shorts: &'static [char],
    /// The long name and aliases.
    pub longs: &'static [&'static str],
    /// The number of values that fills a positional argument, so that a later one can take a
    /// negative number.
    pub min: u8,
    /// The index of the struct that declares the argument, in pre-order of the flattened structs.
    pub group: u8,
    /// A combination of the flags of this module.
    pub flags: u8,
}

impl Argument {
    /// An argument without names, used to fill arrays before they are written.
    pub const EMPTY: Argument = Argument {
        name: "",
        shorts: &[],
        longs: &[],
        min: 0,
        group: 0,
        flags: 0,
    };

    const fn is(&self, flag: u8) -> bool {
        self.flags & flag != 0
    }
}

/// One subcommand of a command.
#[derive(Debug, Clone, Copy)]
pub struct Branch {
    /// The name and aliases.
    pub names: &'static [&'static str],
    /// The index of the subcommand in the command tree, relative to the index of its parent.
    pub node: usize,
}

/// What the parser must know about one command.
#[derive(Debug, Clone, Copy)]
pub struct Syntax {
    /// The arguments, flattened structs included, in field order.
    pub arguments: &'static [Argument],
    /// The subcommands, in variant order.
    branches: &'static [Branch],
    /// The names that an unknown subcommand is compared with.
    suggestions: &'static [&'static str],
    /// Whether the command has the generated `-h`/`--help` flag.
    help_flag: bool,
    /// Whether a positional argument uses `last`.
    last: bool,
    /// The test for a number, when an argument accepts negative numbers. A program without such an
    /// argument does not link it.
    number: Option<fn(&str) -> bool>,
}

impl Syntax {
    /// The syntax of a command.
    pub const fn new(
        arguments: &'static [Argument],
        branches: &'static [Branch],
        suggestions: &'static [&'static str],
        help_flag: bool,
    ) -> Self {
        Syntax {
            arguments,
            branches,
            suggestions,
            help_flag,
            last: any(arguments, LAST),
            number: if any(arguments, NEGATIVE) {
                Some(is_number)
            } else {
                None
            },
        }
    }

    /// The number test for an argument that accepts negative numbers.
    fn number_of(&self, argument: &Argument) -> Option<fn(&str) -> bool> {
        self.number.filter(|_| argument.is(NEGATIVE))
    }
}

/// Concatenates the arguments of a command. Each part is either one argument of the command, or the
/// table of a flattened struct, marked with `true`. The `inherited` flags apply to the flattened
/// structs. `N` must be the number of arguments.
pub const fn flatten<const N: usize>(
    parts: &[(bool, &[Argument])],
    inherited: u8,
) -> [Argument; N] {
    let mut output = [Argument::EMPTY; N];
    let mut position = 0;
    let mut groups = 1;
    let mut part = 0;
    while part < parts.len() {
        let (flattened, arguments) = parts[part];
        let mut next = groups;
        let mut index = 0;
        while index < arguments.len() {
            let mut argument = arguments[index];
            if flattened {
                argument.group = argument.group.saturating_add(groups);
                argument.flags |= inherited;
                if argument.group >= next {
                    next = argument.group.saturating_add(1);
                }
            }
            output[position] = argument;
            position += 1;
            index += 1;
        }
        groups = next;
        part += 1;
    }
    assert!(position == N, "argument count mismatch");
    output
}

/// The position of a parser in the command tree.
#[derive(Debug, Clone, Copy)]
pub struct Cursor<'a, 'r> {
    /// The last raw argument, used to recognise negative numbers.
    raw: Option<&'r Cell<Option<&'a [u8]>>>,
    /// The short and long help of every command of the tree, in pre-order.
    helps: &'static [&'static str],
    /// The index of the command in the tree.
    node: usize,
    /// The version line, when the command has the generated `-V`/`--version` flag.
    version: Option<&'static str>,
}

impl<'a, 'r> Cursor<'a, 'r> {
    /// The position of the root command.
    pub const fn new(
        raw: Option<&'r Cell<Option<&'a [u8]>>>,
        helps: &'static [&'static str],
        version: Option<&'static str>,
    ) -> Self {
        Cursor {
            raw,
            helps,
            node: 0,
            version,
        }
    }

    fn help(&self, long: bool) -> &'static str {
        let index = 2 * self.node + usize::from(long);
        self.helps.get(index).copied().unwrap_or_default()
    }
}

/// The fields that the parser writes.
pub trait Values<'a, A> {
    /// Stores `value` in the argument at `index` of the [`Syntax`], and returns the number of
    /// values of the argument. A flag ignores `value`.
    fn store(&mut self, index: usize, value: A) -> Result<usize, Error<'a>>;
}

/// The command line, without the type of its iterator.
pub trait Source<'a, A> {
    /// The next argument.
    fn argument(&mut self) -> Result<Option<Arg<'a, A>>, Error<'a>>;
    /// The value of the last option, attached to it or given as the next argument.
    fn required_value(&mut self) -> Option<A>;
    /// The value attached to the last option.
    fn attached_value(&mut self) -> Option<A>;
    /// Whether `--` was read.
    fn ended(&self) -> bool;
}

impl<'a, A: Input<'a>, I: Iterator<Item = A>> Source<'a, A> for getargs::Options<A, I> {
    fn argument(&mut self) -> Result<Option<Arg<'a, A>>, Error<'a>> {
        match self.next_arg() {
            Ok(Some(argument)) => arg(argument).map(Some),
            Ok(None) => Ok(None),
            Err(getargs::Error::DoesNotRequireValue(option)) => {
                Err(Error::UnexpectedValue(opt(option)?))
            }
            Err(_) => Err(Error::InvalidArguments),
        }
    }

    fn required_value(&mut self) -> Option<A> {
        self.value().ok()
    }

    fn attached_value(&mut self) -> Option<A> {
        self.value_opt()
    }

    fn ended(&self) -> bool {
        self.opts_ended()
    }
}

/// The `global` options of the parents of a subcommand.
pub trait Globals<'a, A> {
    /// Offers an argument to the parents. Returns `Ok(true)` when one of them consumed it.
    fn offer(
        &mut self,
        argument: Arg<'a, A>,
        source: &mut dyn Source<'a, A>,
    ) -> Result<bool, Error<'a>>;
}

/// The [`Globals`] of a command without parents.
pub struct NoGlobals;

impl<'a, A> Globals<'a, A> for NoGlobals {
    fn offer(&mut self, _: Arg<'a, A>, _: &mut dyn Source<'a, A>) -> Result<bool, Error<'a>> {
        Ok(false)
    }
}

/// A command whose subcommand is being parsed.
pub struct Parent<'p, 'a, A> {
    /// The syntax of the command.
    pub syntax: &'static Syntax,
    /// The fields of the command.
    pub values: &'p mut dyn Values<'a, A>,
    /// The parents of the command.
    pub globals: &'p mut dyn Globals<'a, A>,
}

impl<'a, A: Input<'a>> Globals<'a, A> for Parent<'_, 'a, A> {
    fn offer(
        &mut self,
        argument: Arg<'a, A>,
        source: &mut dyn Source<'a, A>,
    ) -> Result<bool, Error<'a>> {
        // A global option given again is not an error, so it is not counted. A single value is
        // replaced, a collection grows.
        match find(self.syntax, argument) {
            Some((index, option)) if option.is(GLOBAL) => {
                take(self.syntax, option, index, self.values, source)?;
                Ok(true)
            }
            _ => self.globals.offer(argument, source),
        }
    }
}

/// The number of values as a counter. It stops at 255, as [`Argument::min`] does. Thus a collection
/// with a larger minimum counts as filled after 255 values. This only changes which argument takes a
/// negative number.
fn count(values: usize) -> u8 {
    u8::try_from(values).unwrap_or(u8::MAX)
}

/// The option named by `argument`.
fn find<'a, A>(
    syntax: &'static Syntax,
    argument: Arg<'a, A>,
) -> Option<(usize, &'static Argument)> {
    let mut arguments = syntax.arguments.iter().enumerate();
    match argument {
        Arg::Short(short) => arguments.find(|(_, option)| option.shorts.contains(&short)),
        Arg::Long(long) => arguments.find(|(_, option)| option.longs.contains(&long)),
        Arg::Positional(_) => None,
    }
}

/// Reads the value of an option, if it takes one, and stores it.
fn take<'a, A: Input<'a>>(
    syntax: &Syntax,
    option: &Argument,
    index: usize,
    values: &mut dyn Values<'a, A>,
    source: &mut dyn Source<'a, A>,
) -> Result<usize, Error<'a>> {
    let value = if !option.is(VALUE) {
        Some(A::from_text(""))
    } else if option.is(HYPHEN) {
        source.required_value()
    } else {
        match source.attached_value() {
            Some(value) => Some(value),
            None => source
                .required_value()
                .filter(|&value| accepts_value(value, syntax.number_of(option))),
        }
    };
    match value {
        Some(value) => values.store(index, value),
        None => Err(Error::MissingOptionValue(option.name)),
    }
}

/// Stores a negative number, which `getargs` reads as short options, in the first positional
/// argument that accepts it. An option of a struct that precedes the struct of this argument, at most
/// `group`, takes precedence over it.
fn negative<'a, A: Input<'a>>(
    syntax: &'static Syntax,
    seen: &mut [u8],
    number: &'a str,
    group: u8,
    values: &mut dyn Values<'a, A>,
    source: &mut dyn Source<'a, A>,
) -> Result<bool, Error<'a>> {
    let mut filled = true;
    for (index, (positional, seen)) in syntax.arguments.iter().zip(seen).enumerate() {
        if !positional.is(POSITIONAL) {
            continue;
        }
        let free = positional.is(MULTIPLE) || *seen == 0;
        if filled && free && positional.is(NEGATIVE) && positional.group <= group {
            let _ = source.attached_value();
            if positional.is(LAST) {
                return Err(Error::UnexpectedArgument(number));
            }
            *seen = count(values.store(index, A::from_text(number))?);
            return Ok(true);
        }
        filled &= *seen >= positional.min;
    }
    Ok(false)
}

/// The error for an argument that nothing consumed, suggesting a long option.
fn unexpected<'a, A: Input<'a>>(
    syntax: &'static Syntax,
    cursor: &Cursor<'a, '_>,
    argument: Arg<'a, A>,
) -> Error<'a> {
    match argument {
        Arg::Positional(value) => unexpected_argument(value),
        Arg::Short(short) => Error::UnknownOption {
            option: Opt::Short(short),
            suggestion: None,
        },
        Arg::Long(long) => Error::UnknownOption {
            option: Opt::Long(long),
            suggestion: closest(
                long,
                &mut syntax
                    .arguments
                    .iter()
                    .flat_map(|argument| argument.longs.iter().copied())
                    .chain(syntax.help_flag.then_some("help"))
                    .chain(cursor.version.map(|_| "version")),
            ),
        },
    }
}

/// Parses the arguments of one command. `seen` holds one counter for each argument of `syntax`.
///
/// Returns the index of a subcommand when the rest of the command line belongs to it, after moving
/// `cursor` to that subcommand.
pub fn run<'a, A: Input<'a>>(
    syntax: &'static Syntax,
    seen: &mut [u8],
    values: &mut dyn Values<'a, A>,
    cursor: &mut Cursor<'a, '_>,
    source: &mut dyn Source<'a, A>,
    globals: &mut dyn Globals<'a, A>,
) -> Result<Option<usize>, Error<'a>> {
    while let Some(argument) = source.argument()? {
        match argument {
            Arg::Short('h') if syntax.help_flag => return Err(Error::Help(cursor.help(false))),
            Arg::Long("help") if syntax.help_flag => return Err(Error::Help(cursor.help(true))),
            Arg::Short('V') | Arg::Long("version") => {
                if let Some(version) = cursor.version {
                    return Err(Error::Version(version));
                }
            }
            _ => {}
        }
        let option = find(syntax, argument);
        if let (Arg::Short(short), Some(is_number)) = (argument, syntax.number) {
            if let Some(number) = negative_number(cursor.raw, short, is_number) {
                let group = option.map_or(u8::MAX, |(_, option)| option.group);
                if negative(syntax, seen, number, group, values, source)? {
                    continue;
                }
            }
        }
        if let Some((index, option)) = option {
            if seen[index] > 0 && !option.is(MULTIPLE) {
                return Err(Error::RepeatedArgument(option.name));
            }
            seen[index] = count(take(syntax, option, index, values, source)?);
            continue;
        }
        if let Arg::Positional(value) = argument {
            let commands = !syntax.branches.is_empty() && !source.ended();
            if commands {
                if let Ok(name) = value.text() {
                    let found = syntax
                        .branches
                        .iter()
                        .position(|branch| branch.names.contains(&name));
                    if let Some(index) = found {
                        cursor.node += syntax.branches[index].node;
                        cursor.version = None;
                        return Ok(Some(index));
                    }
                }
            }
            let ended = source.ended();
            let free = syntax
                .arguments
                .iter()
                .zip(seen.iter())
                .position(|(own, &seen)| {
                    own.is(POSITIONAL)
                        && (own.is(MULTIPLE) || seen == 0)
                        && if own.is(LAST) {
                            ended
                        } else {
                            !(syntax.last && ended)
                        }
                });
            if let Some(index) = free {
                seen[index] = count(values.store(index, value)?);
                continue;
            }
            if commands {
                return Err(unknown_subcommand(value, &[syntax.suggestions]));
            }
        }
        if !globals.offer(argument, source)? {
            return Err(unexpected(syntax, cursor, argument));
        }
    }
    Ok(None)
}
