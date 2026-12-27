//! An empty path is refused, as in Clap, whatever the features are.

use getargs_derive::{Error, GetArgs};
use std::path::PathBuf;

fn any_path(value: &str) -> Result<PathBuf, &'static str> {
    Ok(PathBuf::from(value))
}

#[derive(Debug, GetArgs)]
struct Files {
    input: PathBuf,
    #[arg(long, default_value = "site")]
    site: PathBuf,
    #[arg(long)]
    log: Option<PathBuf>,
    #[arg(long, value_parser = any_path)]
    any: Option<PathBuf>,
    #[arg(long, default_value = "")]
    text: String,
}

fn refused(arguments: &[&'static str]) -> &'static str {
    match Files::from_args(arguments.iter().copied()) {
        Err(Error::MissingOptionValue(name)) => name,
        other => panic!("{arguments:?}: {other:?}"),
    }
}

#[test]
fn an_empty_path_is_refused() {
    assert_eq!(refused(&[""]), "<INPUT>");
    assert_eq!(refused(&["in", "--site", ""]), "--site <SITE>");
    assert_eq!(refused(&["in", "--log="]), "--log <LOG>");
    assert_eq!(
        Error::MissingOptionValue("<INPUT>").to_string(),
        "a value is required for '<INPUT>' but none was supplied"
    );
}

#[test]
fn other_empty_values_are_accepted() {
    let files = Files::from_args(["in", "--any", "", "--text", ""].into_iter()).unwrap();
    assert_eq!(files.input, PathBuf::from("in"));
    assert_eq!(files.site, PathBuf::from("site"));
    assert_eq!(files.log, None);
    assert_eq!(files.any, Some(PathBuf::new()));
    assert_eq!(files.text, "");
}

#[derive(Debug, GetArgs)]
struct FromEnvironment {
    #[arg(env = "DESTINATION")]
    destination: PathBuf,
}

#[test]
fn an_empty_variable_is_refused() {
    let files = FromEnvironment::from_args_with_env([].into_iter(), |_| Some("out")).unwrap();
    assert_eq!(files.destination, PathBuf::from("out"));

    let error = FromEnvironment::from_args_with_env([].into_iter(), |_| Some("")).unwrap_err();
    assert_eq!(
        error,
        Error::MissingOptionValue("<DESTINATION> [env: DESTINATION]")
    );
}

#[test]
fn an_empty_default_value_is_refused() {
    #[derive(Debug, GetArgs)]
    struct EmptyDefault {
        #[arg(long, default_value = "")]
        root: PathBuf,
    }

    let error = EmptyDefault::from_args([].into_iter()).unwrap_err();
    assert_eq!(error, Error::MissingOptionValue("--root <ROOT>"));
    let given = EmptyDefault::from_args(["--root", "r"].into_iter()).unwrap();
    assert_eq!(given.root, PathBuf::from("r"));
}

#[test]
fn an_empty_path_in_raw_bytes_is_refused() {
    let arguments: [&[u8]; 1] = [b""];
    let error = Files::from_bytes(arguments.into_iter()).unwrap_err();
    assert_eq!(error, Error::MissingOptionValue("<INPUT>"));
}

#[test]
fn an_empty_path_in_a_collection_is_refused() {
    #[derive(Debug, GetArgs)]
    struct Include {
        #[arg(long)]
        include: getargs_derive::Values<PathBuf, 2>,
    }

    let error = Include::from_args(["--include", "a", "--include="].into_iter()).unwrap_err();
    assert_eq!(error, Error::MissingOptionValue("--include <INCLUDE>"));
    let paths = Include::from_args(["--include", "a"].into_iter()).unwrap();
    assert_eq!(paths.include.len(), 1);
}

#[cfg(feature = "std")]
#[test]
fn borrowed_and_collected_paths_are_refused_too() {
    use std::path::Path;

    #[derive(Debug, GetArgs)]
    struct Paths<'a> {
        #[arg(long)]
        root: Option<&'a Path>,
        #[arg(long, value_delimiter = ',', env = "INCLUDE")]
        include: Vec<PathBuf>,
    }

    let error = Paths::from_args(["--root", ""].into_iter()).unwrap_err();
    assert_eq!(error, Error::MissingOptionValue("--root <ROOT>"));
    let error = Paths::from_args(["--include", "a,,b"].into_iter()).unwrap_err();
    assert_eq!(error, Error::MissingOptionValue("--include <INCLUDE>"));
    let error = Paths::from_args_with_env([].into_iter(), |_| Some("")).unwrap_err();
    assert!(matches!(error, Error::MissingOptionValue(_)), "{error}");
    let paths = Paths::from_args(["--root", "r", "--include", "a,b"].into_iter()).unwrap();
    assert_eq!(paths.root, Some(Path::new("r")));
    assert_eq!(paths.include, [PathBuf::from("a"), PathBuf::from("b")]);
}
