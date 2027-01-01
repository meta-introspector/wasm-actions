//! Generate [pipelight](https://github.com/meta-introspector/pipelight)
//! manifests from a Nix flake's `githubActions` matrix.
//!
//! Every entry in the matrix becomes one pipeline, so matrix entries (attribute
//! x system) can run in parallel. The generated manifest uses the current
//! pipelight schema (`pipelines` -> `steps` -> `commands`).

pub mod generate;
pub mod matrix;

pub use generate::{GenerationOptions, Pipeline, Step, generate, generate_default, render_yaml};
pub use matrix::{MatrixEntry, MatrixError, default_os, parse_matrix};

/// Default command used by the `Nix devShell` step.
pub const DEFAULT_DEVSHELL_COMMAND: &str =
    "nix develop .#devShells.{{system}}.default --command true";

/// Default command used by the `Build` step.
pub const DEFAULT_BUILD_COMMAND: &str = "nix build -L .#{{attr}}";

/// Default command used by the `Test / lint` step.
pub const DEFAULT_TEST_COMMAND: &str = "nix build .#{{attr}}.tests";

/// Default commands used by the `Upload artifacts` step.
pub const DEFAULT_ARTIFACT_COMMANDS: [&str; 2] = ["mkdir -p artifacts", "cp -r result artifacts/"];

/// Commands used by the `Gokujo gate` step.
pub const GOKUJO_COMMANDS: [&str; 3] = [
    "lean -o Gokujo.olean Gokujo.lean",
    "lean --run GokujoMain.lean scan .",
    "lean --run GokujoMain.lean sorry .",
];
