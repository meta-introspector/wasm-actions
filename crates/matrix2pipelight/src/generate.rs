//! Pipeline generation and YAML emission.

use std::collections::HashMap;
use std::fmt;
use std::fmt::Write as _;

use crate::matrix::{MatrixEntry, MatrixError, parse_matrix};
use crate::{
    DEFAULT_ARTIFACT_COMMANDS, DEFAULT_BUILD_COMMAND, DEFAULT_DEVSHELL_COMMAND,
    DEFAULT_TEST_COMMAND, GOKUJO_COMMANDS,
};

/// Options controlling manifest generation.
#[derive(Debug, Clone, Default)]
pub struct GenerationOptions {
    /// Only keep entries whose system is in this list. `None` or an empty list
    /// keeps every entry; a non-empty list with no matches is an error.
    pub systems: Option<Vec<String>>,
    /// Override the `Nix devShell` command. Supports `{{attr}}`, `{{system}}`
    /// and `{{name}}`.
    pub devshell_command: Option<String>,
    /// Override the `Build` command. Supports `{{attr}}`, `{{system}}` and
    /// `{{name}}`.
    pub build_command: Option<String>,
    /// Override the `Test / lint` command. Supports `{{attr}}`, `{{system}}`
    /// and `{{name}}`.
    pub test_command: Option<String>,
    /// Override the `Upload artifacts` step with a single command. Supports
    /// `{{attr}}`, `{{system}}` and `{{name}}`.
    pub artifact_command: Option<String>,
    /// Prefix gokujo commands with `cd '<DIR>' && `. `.` or empty means no
    /// prefix.
    pub gokujo_working_directory: Option<String>,
    /// Omit the `Gokujo gate` step.
    pub no_gokujo: bool,
    /// Omit the `Nix devShell` step.
    pub no_dev_shell: bool,
}

/// A single pipeline in the generated manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pipeline {
    /// Pipeline name, e.g. `build (x86_64-linux)`.
    pub name: String,
    /// Steps executed in order.
    pub steps: Vec<Step>,
}

/// A single step in a generated pipeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// Step name, e.g. `Build`.
    pub name: String,
    /// Commands executed in order.
    pub commands: Vec<String>,
}

/// Errors produced while generating a manifest.
#[derive(Debug)]
pub enum GenerateError {
    /// The input matrix could not be parsed.
    Matrix(MatrixError),
    /// A non-empty `--systems` filter did not match any entry.
    NoMatchingSystems(Vec<String>),
}

impl fmt::Display for GenerateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Matrix(error) => write!(f, "{error}"),
            Self::NoMatchingSystems(systems) => {
                write!(f, "no matrix entries match systems: {}", systems.join(", "))
            }
        }
    }
}

impl std::error::Error for GenerateError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Matrix(error) => Some(error),
            Self::NoMatchingSystems(_) => None,
        }
    }
}

impl From<MatrixError> for GenerateError {
    fn from(error: MatrixError) -> Self {
        Self::Matrix(error)
    }
}

/// Generate a pipelight manifest from matrix JSON.
pub fn generate(input: &str, options: &GenerationOptions) -> Result<String, GenerateError> {
    let entries = parse_matrix(input)?;
    let entries = select_entries(entries, options.systems.as_deref())?;
    let pipelines = build_pipelines(&entries, options);
    Ok(render_yaml(&pipelines))
}

/// Generate a pipelight manifest with the default options.
pub fn generate_default(input: &str) -> Result<String, GenerateError> {
    generate(input, &GenerationOptions::default())
}

/// Render already-built pipelines as YAML.
pub fn render_yaml(pipelines: &[Pipeline]) -> String {
    let mut yaml = String::new();
    writeln!(yaml, "pipelines:").expect("writing to a string cannot fail");

    for pipeline in pipelines {
        writeln!(yaml, "  - name: {}", quote(&pipeline.name))
            .expect("writing to a string cannot fail");
        writeln!(yaml, "    steps:").expect("writing to a string cannot fail");

        for step in &pipeline.steps {
            writeln!(yaml, "      - name: {}", quote(&step.name))
                .expect("writing to a string cannot fail");
            writeln!(yaml, "        commands:").expect("writing to a string cannot fail");

            for command in &step.commands {
                writeln!(yaml, "          - {}", quote(command))
                    .expect("writing to a string cannot fail");
            }
        }
    }

    yaml
}

fn select_entries(
    entries: Vec<MatrixEntry>,
    systems: Option<&[String]>,
) -> Result<Vec<MatrixEntry>, GenerateError> {
    let Some(systems) = systems else {
        return Ok(entries);
    };

    if systems.is_empty() {
        return Ok(entries);
    }

    let selected: Vec<MatrixEntry> = entries
        .into_iter()
        .filter(|entry| systems.iter().any(|system| system == &entry.system))
        .collect();

    if selected.is_empty() {
        return Err(GenerateError::NoMatchingSystems(systems.to_owned()));
    }

    Ok(selected)
}

fn build_pipelines(entries: &[MatrixEntry], options: &GenerationOptions) -> Vec<Pipeline> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut pipelines = Vec::with_capacity(entries.len());

    for entry in entries {
        let base = format!("{} ({})", entry.name, entry.system);
        let count = counts.entry(base.clone()).or_insert(0);
        let name = if *count == 0 {
            base.clone()
        } else {
            format!("{base} [#{}]", *count + 1)
        };
        *count += 1;

        pipelines.push(Pipeline {
            name,
            steps: build_steps(entry, options),
        });
    }

    pipelines
}

fn build_steps(entry: &MatrixEntry, options: &GenerationOptions) -> Vec<Step> {
    let mut steps = Vec::with_capacity(4);

    if !options.no_dev_shell {
        let command = render_command(
            options
                .devshell_command
                .as_deref()
                .unwrap_or(DEFAULT_DEVSHELL_COMMAND),
            entry,
        );
        steps.push(Step {
            name: "Nix devShell".to_owned(),
            commands: vec![command],
        });
    }

    let build = render_command(
        options
            .build_command
            .as_deref()
            .unwrap_or(DEFAULT_BUILD_COMMAND),
        entry,
    );
    steps.push(Step {
        name: "Build".to_owned(),
        commands: vec![build],
    });

    let test = render_command(
        options
            .test_command
            .as_deref()
            .unwrap_or(DEFAULT_TEST_COMMAND),
        entry,
    );
    steps.push(Step {
        name: "Test / lint".to_owned(),
        commands: vec![test],
    });

    if !options.no_gokujo {
        let prefix = gokujo_prefix(options.gokujo_working_directory.as_deref());
        let commands = GOKUJO_COMMANDS
            .iter()
            .map(|command| match &prefix {
                Some(prefix) => format!("{prefix}{}", render_command(command, entry)),
                None => render_command(command, entry),
            })
            .collect();

        steps.push(Step {
            name: "Gokujo gate".to_owned(),
            commands,
        });
    }

    let commands = match &options.artifact_command {
        Some(command) => vec![render_command(command, entry)],
        None => DEFAULT_ARTIFACT_COMMANDS
            .iter()
            .map(|command| render_command(command, entry))
            .collect(),
    };

    steps.push(Step {
        name: "Upload artifacts".to_owned(),
        commands,
    });

    steps
}

fn render_command(template: &str, entry: &MatrixEntry) -> String {
    template
        .replace("{{attr}}", &entry.attr)
        .replace("{{system}}", &entry.system)
        .replace("{{name}}", &entry.name)
}

fn gokujo_prefix(directory: Option<&str>) -> Option<String> {
    let directory = directory?;

    if directory.is_empty() || directory == "." {
        return None;
    }

    Some(format!("cd {} && ", shell_quote(directory)))
}

/// Quote a string for use as a single shell word.
fn shell_quote(value: &str) -> String {
    let mut quoted = String::with_capacity(value.len() + 2);
    quoted.push('\'');

    for character in value.chars() {
        if character == '\'' {
            quoted.push_str("'\\''");
        } else {
            quoted.push(character);
        }
    }

    quoted.push('\'');
    quoted
}

/// Quote a scalar as a double-quoted YAML string.
fn quote(value: &str) -> String {
    let mut quoted = String::with_capacity(value.len() + 2);
    quoted.push('"');

    for character in value.chars() {
        match character {
            '\\' => quoted.push_str("\\\\"),
            '"' => quoted.push_str("\\\""),
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            '\t' => quoted.push_str("\\t"),
            character if (character as u32) < 0x20 || character == '\u{7f}' => {
                write!(quoted, "\\u{:04x}", character as u32)
                    .expect("writing to a string cannot fail");
            }
            character => quoted.push(character),
        }
    }

    quoted.push('"');
    quoted
}
