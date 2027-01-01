# wasm-actions

`wasm-actions` is A small library to write GitHub Actions in Rust!

## Example

Please check out [gh-token-gen](https://github.com/oakcask/gh-token-gen).
gh-token-gen is a demonstration of a GitHub Action written in Rust.

## Pipelight matrix generator

`matrix2pipelight` reads a Nix flake's `githubActions` matrix JSON and emits a
[pipelight](https://github.com/meta-introspector/pipelight) manifest with one
pipeline per matrix entry (attribute x system), so matrix builds can run
through pipelight instead of GitHub Actions. Entries are independent, hence
pipelines run in parallel.

### Input

The input is the JSON emitted by a flake output such as
`.#githubActions.matrix`. Accepted shapes:

* `{"include": [...]}`
* `{"matrix": {"include": [...]}}`
* the whole `{"checks": ..., "matrix": {"include": [...]}}` flake output
* a bare JSON array of entries

Each entry has `name`, `system`, `os` (string or list) and `attr` (usually the
full flake path `githubActions.checks.<system>.<name>`). Missing values are
derived:

* missing `name` comes from the last `attr` segment;
* missing `attr` becomes `githubActions.checks.<system>.<name>`;
* missing/empty `os` uses the default for the system:
  `x86_64-linux` -> `ubuntu-24.04`, `x86_64-darwin` -> `macos-13`,
  `aarch64-darwin` -> `macos-14`, `aarch64-linux` -> `ubuntu-24.04-arm`;
  unknown systems get an empty `os` list.

### Usage

Build the binary:

```console
cargo build --release --locked -p matrix2pipelight
```

Generate a manifest from a file or stdin (`-`):

```console
./target/release/matrix2pipelight matrix.json > pipelight.yml
nix eval --json .#githubActions.matrix \
  | ./target/release/matrix2pipelight - > pipelight.yml
```

Options:

```
-o, --output <PATH>               Write to PATH instead of stdout
    --systems <LIST>              Comma-separated systems to keep
    --build-command <COMMAND>     Override the build command
    --devshell-command <COMMAND>  Override the devShell command
    --test-command <COMMAND>      Override the test/lint command
    --artifact-command <COMMAND>  Override the artifact upload command
    --gokujo-working-directory <DIR>
    --no-gokujo
    --no-dev-shell
```

`--systems` keeps exact system matches; an empty list keeps everything, and a
filter with no matches is an error.

Generated pipelines contain, in order:

1. `Nix devShell` — `nix develop .#devShells.{{system}}.default --command true`
2. `Build` — `nix build -L .#{{attr}}`
3. `Test / lint` — `nix build .#{{attr}}.tests`
4. `Gokujo gate` (unless `--no-gokujo`) — `lean -o Gokujo.olean Gokujo.lean`,
   `lean --run GokujoMain.lean scan .`, `lean --run GokujoMain.lean sorry .`
5. `Upload artifacts` — `mkdir -p artifacts`, `cp -r result artifacts/`

`--gokujo-working-directory DIR` prefixes each gokujo command with
`cd '<DIR>' && ` (shell-quoted); `.` or empty means no prefix. `--artifact-command`
replaces the two default upload commands with a single command.

The generated manifest uses the current pipelight schema
(`pipelines` -> `steps` -> `commands`). Use it as the build manifest, or merge
its `pipelines` entries into an existing manifest.

### Example

Input:

```json
{
  "include": [
    { "name": "build", "system": "x86_64-linux", "attr": "githubActions.checks.x86_64-linux.build" }
  ]
}
```

Output:

```yaml
pipelines:
  - name: "build (x86_64-linux)"
    steps:
      - name: "Nix devShell"
        commands:
          - "nix develop .#devShells.x86_64-linux.default --command true"
      - name: "Build"
        commands:
          - "nix build -L .#githubActions.checks.x86_64-linux.build"
      - name: "Test / lint"
        commands:
          - "nix build .#githubActions.checks.x86_64-linux.build.tests"
      - name: "Gokujo gate"
        commands:
          - "lean -o Gokujo.olean Gokujo.lean"
          - "lean --run GokujoMain.lean scan ."
          - "lean --run GokujoMain.lean sorry ."
      - name: "Upload artifacts"
        commands:
          - "mkdir -p artifacts"
          - "cp -r result artifacts/"
```

### lean-worker

For `meta-introspector/lean-worker`, generate the manifest with the gokujo
working directory set to `minimal/`:

```console
nix eval --json .#githubActions.matrix \
  | matrix2pipelight --gokujo-working-directory minimal/ - > pipelight.yml
```

The generated manifest uses the current `pipelines`/`steps`/`commands` schema,
while lean-worker's existing `pipelight.yml` uses the older
`stages`/`artifacts`/`deploy` schema, so use the generated file as the build
manifest or merge its `pipelines` entries accordingly.

## Documentation

(comming soon...)
