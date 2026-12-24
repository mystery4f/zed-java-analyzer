# zed-java-analyzer

A [Zed](https://zed.dev) extension that connects Zed to
[java-analyzer](https://github.com/l0ng-ai/java-analyzer):

- `java-analyzer lsp` as a Java language server.
- `java-analyzer dap` as a Java debug adapter.
- Java main class runnables (tasks tagged `java-main`) as debug scenarios.

## Requirements

- `java-analyzer` 0.3.35 or newer, either on `PATH` or pointed to in Zed's settings.
- The official [Java extension](https://github.com/zed-extensions/java) is still needed for the
  Java grammar and the runnable/test tasks.

## Install

Install it as a dev extension: open Zed's extension list (`zed: extensions`), click
**Install Dev Extension**, and select this repository. Zed runs
`cargo build --release --target wasm32-wasip2` itself.

## Configure

Requires `languages.Java` so the debugger and language server use this extension instead of
`jdtls`/`Java`:

```json
{
  "languages": {
    "Java": {
      "language_servers": ["java-analyzer"],
      "debuggers": ["java-analyzer"]
    }
  },
  "lsp": {
    "java-analyzer": {
      "binary": {
        "path": "C:/Users/you/.pi/agent/bin/java-analyzer.exe",
        "arguments": ["lsp"]
      }
    }
  },
  "dap": {
    "java-analyzer": {
      "binary": "C:/Users/you/.pi/agent/bin/java-analyzer.exe"
    }
  }
}
```

When `java-analyzer` is on `PATH`, the `binary` entries can be dropped.

## Debug

Use the **Debug** code action on a Java main class and pick the runnable (`Run <Class>`): the
extension turns it into a `launch` configuration with `mainClass`, `projectRoot` and `cwd`.

For anything else (arguments, environment, attach to a JDWP port), add entries to
`.zed/debug.json`:

```json
[
  {
    "label": "Launch Main",
    "adapter": "java-analyzer",
    "request": "launch",
    "mainClass": "com.example.Main",
    "args": ["--verbose"],
    "cwd": "$ZED_WORKTREE_ROOT",
    "projectRoot": "$ZED_WORKTREE_ROOT"
  },
  {
    "label": "Attach 5005",
    "adapter": "java-analyzer",
    "request": "attach",
    "hostName": "localhost",
    "port": 5005,
    "projectRoot": "$ZED_WORKTREE_ROOT"
  }
]
```

`java-analyzer dap` resolves the class path from the Maven/Gradle project itself; compile first
(`mvn -q install -DskipTests` or the project's build task) so the output directories exist.

## Limitations

- JUnit test runnables are not turned into debug scenarios: `java-analyzer` has no JUnit test
  runner, and the test class path is not computed by this extension.
- `Attach` by process id is not supported by `java-analyzer`; attach by port only.
