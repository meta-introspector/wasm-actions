use matrix2pipelight::{GenerationOptions, MatrixEntry, default_os, generate, parse_matrix};
use yaml_rust::{Yaml, YamlLoader};

const FIXTURE: &str = include_str!("fixtures/matrix.json");

fn yaml_array<'a>(value: &'a Yaml, context: &str) -> &'a Vec<Yaml> {
    match value {
        Yaml::Array(array) => array,
        other => panic!("{context} must be an array, got {other:?}"),
    }
}

fn yaml_string<'a>(value: &'a Yaml, context: &str) -> &'a str {
    match value {
        Yaml::String(value) => value,
        other => panic!("{context} must be a string, got {other:?}"),
    }
}

fn yaml_document(yaml: &str) -> Yaml {
    let documents = YamlLoader::load_from_str(yaml).expect("generated YAML is valid");
    assert_eq!(documents.len(), 1, "expected a single YAML document");
    documents.into_iter().next().expect("document")
}

fn pipelines(document: &Yaml) -> Vec<&Yaml> {
    yaml_array(&document["pipelines"], "`pipelines`")
        .iter()
        .collect()
}

fn pipeline(document: &Yaml, index: usize) -> &Yaml {
    pipelines(document)[index]
}

fn pipeline_names(document: &Yaml) -> Vec<String> {
    pipelines(document)
        .iter()
        .map(|pipeline| yaml_string(&pipeline["name"], "pipeline name").to_owned())
        .collect()
}

fn steps(pipeline: &Yaml) -> Vec<&Yaml> {
    yaml_array(&pipeline["steps"], "pipeline `steps`")
        .iter()
        .collect()
}

fn step_names(pipeline: &Yaml) -> Vec<String> {
    steps(pipeline)
        .iter()
        .map(|step| yaml_string(&step["name"], "step name").to_owned())
        .collect()
}

fn commands(step: &Yaml) -> Vec<String> {
    yaml_array(&step["commands"], "step `commands`")
        .iter()
        .map(|command| yaml_string(command, "command").to_owned())
        .collect()
}

fn generate_yaml(input: &str, options: &GenerationOptions) -> Yaml {
    let yaml = generate(input, options).expect("generation should succeed");
    yaml_document(&yaml)
}

fn standard_options() -> GenerationOptions {
    GenerationOptions::default()
}

#[test]
fn generates_one_pipeline_per_matrix_entry_with_standard_steps() {
    let input = r#"{
      "include": [
        { "name": "build", "system": "x86_64-linux", "attr": "githubActions.checks.x86_64-linux.build" },
        { "name": "test", "system": "aarch64-darwin", "attr": "githubActions.checks.aarch64-darwin.test" }
      ]
    }"#;

    let document = generate_yaml(input, &standard_options());

    assert_eq!(
        pipeline_names(&document),
        vec!["build (x86_64-linux)", "test (aarch64-darwin)"]
    );

    assert_eq!(
        step_names(pipeline(&document, 0)),
        [
            "Nix devShell",
            "Build",
            "Test / lint",
            "Gokujo gate",
            "Upload artifacts"
        ]
    );

    assert_eq!(
        commands(steps(pipeline(&document, 0))[0]),
        ["nix develop .#devShells.x86_64-linux.default --command true"]
    );
    assert_eq!(
        commands(steps(pipeline(&document, 0))[1]),
        ["nix build -L .#githubActions.checks.x86_64-linux.build"]
    );
    assert_eq!(
        commands(steps(pipeline(&document, 0))[2]),
        ["nix build .#githubActions.checks.x86_64-linux.build.tests"]
    );
    assert_eq!(
        commands(steps(pipeline(&document, 0))[3]),
        [
            "lean -o Gokujo.olean Gokujo.lean",
            "lean --run GokujoMain.lean scan .",
            "lean --run GokujoMain.lean sorry .",
        ]
    );
    assert_eq!(
        commands(steps(pipeline(&document, 0))[4]),
        ["mkdir -p artifacts", "cp -r result artifacts/"]
    );

    assert_eq!(
        commands(steps(pipeline(&document, 1))[1]),
        ["nix build -L .#githubActions.checks.aarch64-darwin.test"]
    );
    assert_eq!(
        commands(steps(pipeline(&document, 1))[2]),
        ["nix build .#githubActions.checks.aarch64-darwin.test.tests"]
    );
}

#[test]
fn accepts_all_documented_input_shapes() {
    let bare = r#"[
      { "name": "build", "system": "x86_64-linux", "attr": "githubActions.checks.x86_64-linux.build" }
    ]"#;
    let nested = r#"{
      "matrix": {
        "include": [
          { "name": "build", "system": "x86_64-linux", "attr": "githubActions.checks.x86_64-linux.build" }
        ]
      }
    }"#;
    let flake_output = r#"{
      "checks": { "x86_64-linux": { "build": null } },
      "matrix": {
        "include": [
          { "name": "build", "system": "x86_64-linux", "attr": "githubActions.checks.x86_64-linux.build" }
        ]
      }
    }"#;

    for input in [bare, nested, flake_output] {
        let document = generate_yaml(input, &standard_options());
        assert_eq!(
            pipeline_names(&document),
            vec!["build (x86_64-linux)"],
            "input: {input}"
        );
    }
}

#[test]
fn derives_missing_name_and_attr() {
    let input = r#"{
      "include": [
        { "system": "x86_64-linux", "attr": "githubActions.checks.x86_64-linux.build" },
        { "name": "test", "system": "aarch64-darwin" }
      ]
    }"#;

    let document = generate_yaml(input, &standard_options());

    assert_eq!(
        pipeline_names(&document),
        vec!["build (x86_64-linux)", "test (aarch64-darwin)"]
    );
    assert_eq!(
        commands(steps(pipeline(&document, 0))[1]),
        ["nix build -L .#githubActions.checks.x86_64-linux.build"]
    );
    assert_eq!(
        commands(steps(pipeline(&document, 1))[1]),
        ["nix build -L .#githubActions.checks.aarch64-darwin.test"]
    );
}

#[test]
fn maps_default_operating_systems() {
    assert_eq!(default_os("x86_64-linux"), vec!["ubuntu-24.04"]);
    assert_eq!(default_os("x86_64-darwin"), vec!["macos-13"]);
    assert_eq!(default_os("aarch64-darwin"), vec!["macos-14"]);
    assert_eq!(default_os("aarch64-linux"), vec!["ubuntu-24.04-arm"]);
    assert!(default_os("riscv64-linux").is_empty());
}

#[test]
fn accepts_unknown_systems_and_explicit_operating_systems() {
    let input = r#"{
      "include": [
        { "name": "unknown", "system": "riscv64-linux", "os": "generic" },
        { "name": "list", "system": "x86_64-linux", "os": ["ubuntu-24.04", "ubuntu-22.04"] },
        { "name": "empty", "system": "x86_64-linux", "os": [] }
      ]
    }"#;

    let entries: Vec<MatrixEntry> = parse_matrix(input).expect("matrix should parse");

    assert_eq!(entries[0].os, vec!["generic"]);
    assert_eq!(entries[1].os, vec!["ubuntu-24.04", "ubuntu-22.04"]);
    assert_eq!(entries[2].os, vec!["ubuntu-24.04"]);
    assert_eq!(
        entries[0].attr,
        "githubActions.checks.riscv64-linux.unknown"
    );
}

#[test]
fn filters_by_exact_system() {
    let input = r#"{
      "include": [
        { "name": "build", "system": "x86_64-linux", "attr": "githubActions.checks.x86_64-linux.build" },
        { "name": "build", "system": "aarch64-linux", "attr": "githubActions.checks.aarch64-linux.build" },
        { "name": "build", "system": "x86_64-darwin", "attr": "githubActions.checks.x86_64-darwin.build" }
      ]
    }"#;

    let options = GenerationOptions {
        systems: Some(vec!["x86_64-linux".to_owned(), "aarch64-darwin".to_owned()]),
        ..GenerationOptions::default()
    };
    assert_eq!(
        pipeline_names(&generate_yaml(input, &options)),
        vec!["build (x86_64-linux)"]
    );

    let options = GenerationOptions {
        systems: Some(Vec::new()),
        ..GenerationOptions::default()
    };
    assert_eq!(pipeline_names(&generate_yaml(input, &options)).len(), 3);

    let options = GenerationOptions {
        systems: Some(vec!["x86_64".to_owned()]),
        ..GenerationOptions::default()
    };
    assert!(
        generate(input, &options).is_err(),
        "system filtering must be exact"
    );

    let options = GenerationOptions {
        systems: Some(vec!["aarch64-darwin".to_owned()]),
        ..GenerationOptions::default()
    };
    let error = generate(input, &options).expect_err("no matching systems should fail");
    assert!(error.to_string().contains("aarch64-darwin"));
}

#[test]
fn deduplicates_pipeline_names() {
    let input = r#"{
      "include": [
        { "name": "build", "system": "x86_64-linux", "attr": "githubActions.checks.x86_64-linux.build" },
        { "name": "build", "system": "x86_64-linux", "attr": "githubActions.checks.x86_64-linux.build" },
        { "name": "build", "system": "aarch64-linux", "attr": "githubActions.checks.aarch64-linux.build" },
        { "name": "build", "system": "x86_64-linux", "attr": "githubActions.checks.x86_64-linux.build" }
      ]
    }"#;

    let document = generate_yaml(input, &standard_options());

    assert_eq!(
        pipeline_names(&document),
        [
            "build (x86_64-linux)",
            "build (x86_64-linux) [#2]",
            "build (aarch64-linux)",
            "build (x86_64-linux) [#3]",
        ]
    );
}

#[test]
fn quotes_and_escapes_scalars() {
    let name = "quo\"te\\back\nline\ttab\rcarriage";
    let input = format!(
        r#"{{"include":[{{"name":{},"system":"x86_64-linux","attr":"githubActions.checks.x86_64-linux.build"}}]}}"#,
        serde_json::to_string(name).expect("serialize name")
    );

    let yaml = generate(&input, &standard_options()).expect("generation should succeed");

    assert!(yaml.contains("\\n"), "newline should be escaped");
    assert!(yaml.contains("\\t"), "tab should be escaped");
    assert!(yaml.contains("\\r"), "carriage return should be escaped");
    assert!(yaml.contains("\\\""), "quote should be escaped");
    assert!(yaml.contains("\\\\"), "backslash should be escaped");

    let document = yaml_document(&yaml);
    assert_eq!(
        pipeline_names(&document),
        vec![format!("{name} (x86_64-linux)")]
    );
}

#[test]
fn drops_optional_steps() {
    let input = r#"{"include":[{"name":"build","system":"x86_64-linux","attr":"githubActions.checks.x86_64-linux.build"}]}"#;
    let options = GenerationOptions {
        no_gokujo: true,
        no_dev_shell: true,
        ..GenerationOptions::default()
    };

    let document = generate_yaml(input, &options);
    assert_eq!(
        step_names(pipeline(&document, 0)),
        ["Build", "Test / lint", "Upload artifacts"]
    );
}

#[test]
fn applies_command_overrides() {
    let input = r#"{"include":[{"name":"build","system":"x86_64-linux","attr":"githubActions.checks.x86_64-linux.build"}]}"#;
    let options = GenerationOptions {
        devshell_command: Some("devshell {{system}}".to_owned()),
        build_command: Some("build {{attr}} {{name}}".to_owned()),
        test_command: Some("test {{system}}".to_owned()),
        artifact_command: Some("upload {{name}}".to_owned()),
        ..GenerationOptions::default()
    };

    let document = generate_yaml(input, &options);
    let steps = steps(pipeline(&document, 0));

    assert_eq!(commands(steps[0]), ["devshell x86_64-linux"]);
    assert_eq!(
        commands(steps[1]),
        ["build githubActions.checks.x86_64-linux.build build"]
    );
    assert_eq!(commands(steps[2]), ["test x86_64-linux"]);
    assert_eq!(
        commands(steps[3]),
        [
            "lean -o Gokujo.olean Gokujo.lean",
            "lean --run GokujoMain.lean scan .",
            "lean --run GokujoMain.lean sorry .",
        ]
    );
    assert_eq!(commands(steps[4]), ["upload build"]);
}

#[test]
fn prefixes_gokujo_commands_with_working_directory() {
    let input = r#"{"include":[{"name":"build","system":"x86_64-linux","attr":"githubActions.checks.x86_64-linux.build"}]}"#;

    let options = GenerationOptions {
        gokujo_working_directory: Some("minimal/".to_owned()),
        ..GenerationOptions::default()
    };
    let document = generate_yaml(input, &options);
    assert_eq!(
        commands(steps(pipeline(&document, 0))[3]),
        [
            "cd 'minimal/' && lean -o Gokujo.olean Gokujo.lean",
            "cd 'minimal/' && lean --run GokujoMain.lean scan .",
            "cd 'minimal/' && lean --run GokujoMain.lean sorry .",
        ]
    );

    let options = GenerationOptions {
        gokujo_working_directory: Some(".".to_owned()),
        ..GenerationOptions::default()
    };
    let document = generate_yaml(input, &options);
    assert_eq!(
        commands(steps(pipeline(&document, 0))[3])[0],
        "lean -o Gokujo.olean Gokujo.lean"
    );

    let options = GenerationOptions {
        gokujo_working_directory: Some("a b/c'd".to_owned()),
        ..GenerationOptions::default()
    };
    let document = generate_yaml(input, &options);
    assert_eq!(
        commands(steps(pipeline(&document, 0))[3])[0],
        "cd 'a b/c'\\''d' && lean -o Gokujo.olean Gokujo.lean"
    );
}

#[test]
fn reports_invalid_input() {
    assert!(generate("{not json", &GenerationOptions::default()).is_err());
    assert!(generate("{}", &GenerationOptions::default()).is_err());
    assert!(generate("[]", &GenerationOptions::default()).is_err());
    assert!(
        generate(
            r#"{"include":[{"name":"build"}]}"#,
            &GenerationOptions::default()
        )
        .is_err()
    );

    let input = r#"{"include":[{"name":"build","system":"x86_64-linux","attr":"githubActions.checks.x86_64-linux.build"}]}"#;
    let options = GenerationOptions {
        systems: Some(vec!["aarch64-darwin".to_owned()]),
        ..GenerationOptions::default()
    };
    let error = generate(input, &options).expect_err("no matching systems should fail");
    assert!(error.to_string().contains("aarch64-darwin"));
}

#[test]
fn generates_all_fixture_entries() {
    let document = generate_yaml(FIXTURE, &standard_options());

    assert_eq!(pipelines(&document).len(), 8);
    assert_eq!(pipeline_names(&document)[0], "build (x86_64-linux)");
    assert_eq!(pipeline_names(&document)[7], "test (aarch64-linux)");

    for pipeline in pipelines(&document) {
        assert_eq!(
            step_names(pipeline),
            [
                "Nix devShell",
                "Build",
                "Test / lint",
                "Gokujo gate",
                "Upload artifacts"
            ]
        );
    }

    let options = GenerationOptions {
        systems: Some(vec!["aarch64-darwin".to_owned()]),
        ..GenerationOptions::default()
    };
    let document = generate_yaml(FIXTURE, &options);
    assert_eq!(
        pipeline_names(&document),
        ["build (aarch64-darwin)", "test (aarch64-darwin)"]
    );
}
