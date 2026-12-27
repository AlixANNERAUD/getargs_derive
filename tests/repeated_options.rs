//! An option or a flag that holds a single value is given at most once, as in Clap.

use getargs_derive::{Error, GetArgs, Subcommand};

#[derive(Debug, PartialEq, GetArgs)]
struct Shared {
    #[arg(long)]
    level: Option<u8>,
}

#[derive(Debug, PartialEq, GetArgs)]
struct Cli<'a> {
    #[arg(short, long, alias = "destination")]
    output: Option<&'a str>,
    #[arg(short, default_value_t = 1)]
    jobs: u8,
    #[arg(short, long)]
    force: bool,
    #[arg(long = "no-color", action = SetFalse)]
    color: bool,
    #[arg(long, action = Set, default_value_t = true)]
    cache: bool,
    #[arg(short, long, action = Count)]
    verbose: u8,
    #[command(flatten)]
    shared: Shared,
}

fn repeated(arguments: &[&'static str]) -> &'static str {
    match Cli::from_args(arguments.iter().copied()) {
        Err(Error::RepeatedArgument(name)) => name,
        other => panic!("{arguments:?}: {other:?}"),
    }
}

#[test]
fn an_option_given_twice_is_refused() {
    let output = "--output <OUTPUT>";
    assert_eq!(repeated(&["--output", "a", "--output", "b"]), output);
    assert_eq!(repeated(&["--output=a", "-f", "-ob"]), output);
    assert_eq!(repeated(&["-o", "a", "--destination", "a"]), output);
    assert_eq!(repeated(&["-j1", "-j2"]), "-j <JOBS>");
    assert_eq!(
        repeated(&["--cache", "false", "--cache", "true"]),
        "--cache <CACHE>"
    );
    assert_eq!(
        repeated(&["--level", "1", "--level", "2"]),
        "--level <LEVEL>"
    );
}

#[test]
fn a_flag_given_twice_is_refused() {
    assert_eq!(repeated(&["-ff"]), "--force");
    assert_eq!(repeated(&["-f", "--force"]), "--force");
    assert_eq!(repeated(&["--no-color", "--no-color"]), "--no-color");
}

#[test]
fn a_count_flag_is_still_repeated() {
    let cli = Cli::from_args(["-vv", "-f", "--verbose"].into_iter()).unwrap();
    assert_eq!(cli.verbose, 3);
}

#[test]
fn the_message_is_the_one_of_clap() {
    assert_eq!(
        Error::RepeatedArgument("--output <OUTPUT>").to_string(),
        "the argument '--output <OUTPUT>' cannot be used multiple times"
    );
}

#[derive(Debug, PartialEq, Subcommand)]
enum Command {
    Run {
        #[arg(long)]
        port: Option<u16>,
    },
}

#[derive(Debug, PartialEq, GetArgs)]
struct Global {
    #[arg(long, global = true)]
    level: Option<u8>,
    #[arg(long, global = true)]
    quiet: bool,
    #[command(subcommand)]
    command: Command,
}

#[test]
fn an_option_of_a_subcommand_given_twice_is_refused() {
    let error = Global::from_args(["run", "--port", "1", "--port", "2"].into_iter()).unwrap_err();
    assert_eq!(error, Error::RepeatedArgument("--port <PORT>"));
}

#[test]
fn a_global_option_can_be_replaced_after_the_subcommand() {
    let arguments = ["--level", "1", "--quiet", "run", "--level", "2", "--quiet"];
    let cli = Global::from_args(arguments.into_iter()).unwrap();
    assert_eq!(cli.level, Some(2));
    assert!(cli.quiet);

    let error = Global::from_args(["--level", "1", "--level", "2", "run"].into_iter()).unwrap_err();
    assert_eq!(error, Error::RepeatedArgument("--level <LEVEL>"));
}

/// The parser does not record where the first occurrence was, unlike Clap.
#[test]
fn a_global_option_given_twice_after_the_subcommand_takes_the_later_value() {
    let cli = Global::from_args(["run", "--level", "1", "--level", "2"].into_iter()).unwrap();
    assert_eq!(cli.level, Some(2));
}

#[derive(Debug, GetArgs)]
struct GlobalLogging {
    #[arg(long, global = true)]
    format: Option<String>,
}

#[derive(Debug, Subcommand)]
enum Outer {
    Token {
        #[command(subcommand)]
        command: Command,
    },
}

#[derive(Debug, GetArgs)]
struct Nested {
    #[command(flatten)]
    logging: GlobalLogging,
    #[command(subcommand)]
    command: Outer,
}

#[test]
fn a_flattened_global_option_can_be_replaced_after_a_nested_subcommand() {
    let arguments = [
        "--format", "a", "token", "--format", "b", "run", "--format", "c",
    ];
    let cli = Nested::from_args(arguments.into_iter()).unwrap();
    assert_eq!(cli.logging.format.as_deref(), Some("c"));
    let Outer::Token { command } = cli.command;
    assert_eq!(command, Command::Run { port: None });

    let arguments = ["--format", "a", "--format", "b", "token", "run"];
    let error = Nested::from_args(arguments.into_iter()).unwrap_err();
    assert_eq!(error, Error::RepeatedArgument("--format <FORMAT>"));
}
