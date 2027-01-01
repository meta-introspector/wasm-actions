//! Command-line interface for `matrix2pipelight`.

use std::env;
use std::fs;
use std::io::{self, Read, Write};
use std::process::ExitCode;

use matrix2pipelight::{GenerationOptions, generate};

const USAGE: &str = "\
Usage: matrix2pipelight [OPTIONS] <MATRIX>

Reads a Nix flake githubActions matrix (JSON) and writes a pipelight manifest.

Arguments:
  <MATRIX>                  Matrix JSON file, or - to read stdin

Options:
  -o, --output <PATH>               Write to PATH instead of stdout
      --systems <LIST>              Comma-separated systems to keep
      --build-command <COMMAND>     Override the build command
      --devshell-command <COMMAND>  Override the devShell command
      --test-command <COMMAND>      Override the test/lint command
      --artifact-command <COMMAND>  Override the artifact upload command
      --gokujo-working-directory <DIR>
      --no-gokujo
      --no-dev-shell
  -h, --help
  -V, --version
";

#[derive(Debug)]
enum CliError {
    Usage(String),
    Runtime(String),
}

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Usage(message) => f.write_str(message),
            Self::Runtime(message) => f.write_str(message),
        }
    }
}

#[derive(Default)]
struct Options {
    output: Option<String>,
    generation: GenerationOptions,
}

enum Parsed {
    Help,
    Version,
    Run { options: Options, matrix: String },
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();

    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(CliError::Usage(message)) => {
            eprintln!("error: {message}");
            eprintln!();
            eprint!("{USAGE}");
            ExitCode::from(2)
        }
        Err(CliError::Runtime(message)) => {
            eprintln!("error: {message}");
            ExitCode::from(1)
        }
    }
}

fn run(args: &[String]) -> Result<(), CliError> {
    match parse_args(args)? {
        Parsed::Help => {
            print!("{USAGE}");
            Ok(())
        }
        Parsed::Version => {
            println!("matrix2pipelight {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Parsed::Run { options, matrix } => run_with_options(&options, &matrix),
    }
}

fn run_with_options(options: &Options, matrix: &str) -> Result<(), CliError> {
    let input = if matrix == "-" {
        let mut input = String::new();
        io::stdin()
            .read_to_string(&mut input)
            .map_err(|error| CliError::Runtime(format!("failed to read stdin: {error}")))?;
        input
    } else {
        fs::read_to_string(matrix)
            .map_err(|error| CliError::Runtime(format!("failed to read {matrix}: {error}")))?
    };

    let yaml = generate(&input, &options.generation)
        .map_err(|error| CliError::Runtime(error.to_string()))?;

    match &options.output {
        Some(path) => fs::write(path, yaml)
            .map_err(|error| CliError::Runtime(format!("failed to write {path}: {error}")))?,
        None => io::stdout()
            .write_all(yaml.as_bytes())
            .map_err(|error| CliError::Runtime(format!("failed to write stdout: {error}")))?,
    }

    Ok(())
}

fn parse_args(args: &[String]) -> Result<Parsed, CliError> {
    let mut options = Options::default();
    let mut matrix: Option<String> = None;
    let mut index = 0;

    while index < args.len() {
        let arg = args[index].clone();

        if let Some((flag, value)) = split_equals(&arg) {
            match flag {
                "--output" => options.output = Some(value.to_owned()),
                "--systems" => options.generation.systems = parse_systems(value),
                "--build-command" => options.generation.build_command = Some(value.to_owned()),
                "--devshell-command" => {
                    options.generation.devshell_command = Some(value.to_owned())
                }
                "--test-command" => options.generation.test_command = Some(value.to_owned()),
                "--artifact-command" => {
                    options.generation.artifact_command = Some(value.to_owned())
                }
                "--gokujo-working-directory" => {
                    options.generation.gokujo_working_directory = Some(value.to_owned());
                }
                _ => return Err(CliError::Usage(format!("unknown option: {flag}"))),
            }
            index += 1;
            continue;
        }

        match arg.as_str() {
            "-h" | "--help" => return Ok(Parsed::Help),
            "-V" | "--version" => return Ok(Parsed::Version),
            "-o" | "--output" => options.output = Some(take_value(args, &mut index, &arg)?),
            "--systems" => {
                let value = take_value(args, &mut index, &arg)?;
                options.generation.systems = parse_systems(&value);
            }
            "--build-command" => {
                options.generation.build_command = Some(take_value(args, &mut index, &arg)?);
            }
            "--devshell-command" => {
                options.generation.devshell_command = Some(take_value(args, &mut index, &arg)?);
            }
            "--test-command" => {
                options.generation.test_command = Some(take_value(args, &mut index, &arg)?);
            }
            "--artifact-command" => {
                options.generation.artifact_command = Some(take_value(args, &mut index, &arg)?);
            }
            "--gokujo-working-directory" => {
                options.generation.gokujo_working_directory =
                    Some(take_value(args, &mut index, &arg)?);
            }
            "--no-gokujo" => options.generation.no_gokujo = true,
            "--no-dev-shell" => options.generation.no_dev_shell = true,
            "-" => set_matrix(&mut matrix, arg)?,
            _ if arg.starts_with('-') => {
                return Err(CliError::Usage(format!("unknown option: {arg}")));
            }
            _ => set_matrix(&mut matrix, arg)?,
        }

        index += 1;
    }

    let Some(matrix) = matrix else {
        return Err(CliError::Usage("missing <MATRIX> argument".to_owned()));
    };

    Ok(Parsed::Run { options, matrix })
}

fn set_matrix(matrix: &mut Option<String>, value: String) -> Result<(), CliError> {
    if matrix.is_some() {
        return Err(CliError::Usage(
            "expected at most one <MATRIX> argument".to_owned(),
        ));
    }

    *matrix = Some(value);
    Ok(())
}

fn take_value(args: &[String], index: &mut usize, flag: &str) -> Result<String, CliError> {
    let value = args
        .get(*index + 1)
        .cloned()
        .ok_or_else(|| CliError::Usage(format!("{flag} requires a value")))?;

    *index += 1;
    Ok(value)
}

fn parse_systems(value: &str) -> Option<Vec<String>> {
    let systems: Vec<String> = value
        .split(',')
        .map(str::trim)
        .filter(|system| !system.is_empty())
        .map(str::to_owned)
        .collect();

    if systems.is_empty() {
        None
    } else {
        Some(systems)
    }
}

/// Split `--flag=value` into a flag and value. Only long options use this form.
fn split_equals(arg: &str) -> Option<(&str, &str)> {
    let (flag, value) = arg.split_once('=')?;

    if flag.starts_with("--") {
        Some((flag, value))
    } else {
        None
    }
}
